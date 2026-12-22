//! Tray icon, menu, hotkeys and the reactions to broadcasts.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::wear::{Act, Ears, LowBattery};
use crate::{audio, battery, config, media};

const WM_TRAY: u32 = WM_APP + 1;
const WM_DONE: u32 = WM_APP + 2;
const ID_CONNECT: usize = 1;
const ID_RELEASE: usize = 2;
const ID_STARTUP: usize = 3;
const ID_QUIT: usize = 4;
const ID_PLAY: usize = 5;
const ID_NEXT: usize = 6;
const ID_PREVIOUS: usize = 7;
const ID_MUTE: usize = 8;
const ID_AUTOPAUSE: usize = 9;
const ID_SETTINGS: usize = 10;
const HOTKEY_SWITCH: i32 = 1;
const HOTKEY_MUTE: i32 = 2;
const TIP_TIMER: usize = 1;
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("PodSwitch");

static NEEDLE: OnceLock<String> = OnceLock::new();
static BUSY: AtomicBool = AtomicBool::new(false);
static MESSAGE: Mutex<String> = Mutex::new(String::new());
static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
static SETTINGS: Mutex<Option<config::Config>> = Mutex::new(None);
static MIC_MUTED: AtomicBool = AtomicBool::new(false);
static AUTOPAUSE: AtomicBool = AtomicBool::new(true);
static EARS: Mutex<Option<Ears>> = Mutex::new(None);
static LOW: Mutex<Option<LowBattery>> = Mutex::new(None);

#[derive(Clone, Copy)]
enum Action {
    Toggle,
    Connect,
    Release,
}

pub fn run(needle: String) {
    let _ = NEEDLE.set(needle);
    audio::init_com();
    unsafe {
        // One copy only.
        let _mutex = CreateMutexW(None, true, w!("Local\\PodSwitch"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let instance = GetModuleHandleW(None).expect("module handle");
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("PodSwitch"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let _ = TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class.lpszClassName,
            w!("PodSwitch"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .expect("window");
        let first_run = !config::path().exists();
        if first_run {
            config::save(&config::Config::default());
        }
        notify(hwnd, NIM_ADD, None);
        apply_settings(hwnd);
        if first_run {
            let hotkey = settings().switch;
            let text = format!("I'm in your tray. Click the icon or press {hotkey} to move your AirPods here or back to your phone.");
            notify(hwnd, NIM_MODIFY, Some(&text));
        }
        // Lives as long as the tray. No Bluetooth LE just means no battery line.
        let _watcher = battery::watch(on_broadcast);
        SetTimer(Some(hwnd), TIP_TIMER, 5000, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
        notify(hwnd, NIM_DELETE, None);
    }
}

/// Registers hotkeys again whenever the settings file has changed.
unsafe fn apply_settings(hwnd: HWND) {
    let new = config::load();
    {
        let mut current = SETTINGS.lock().unwrap();
        if current.as_ref() == Some(&new) {
            return;
        }
        *current = Some(new.clone());
    }
    AUTOPAUSE.store(new.autopause, Ordering::SeqCst);
    let mut failed = Vec::new();
    for (id, text) in [(HOTKEY_SWITCH, &new.switch), (HOTKEY_MUTE, &new.mute)] {
        let _ = UnregisterHotKey(Some(hwnd), id);
        let registered = config::parse_hotkey(text).is_some_and(|k| {
            RegisterHotKey(Some(hwnd), id, HOT_KEY_MODIFIERS(k.modifiers) | MOD_NOREPEAT, k.key).is_ok()
        });
        if !registered {
            failed.push(text.as_str());
        }
    }
    if !failed.is_empty() {
        let text = format!("Hotkey not usable: {}. Change it in Settings.", failed.join(", "));
        notify(hwnd, NIM_MODIFY, Some(&text));
    }
}

fn settings() -> config::Config {
    SETTINGS.lock().unwrap().clone().unwrap_or_default()
}

/// Runs on the Bluetooth thread, a few times a second while AirPods are near.
fn on_broadcast(data: &[u8], _rssi: i16) {
    if !AUTOPAUSE.load(Ordering::SeqCst) {
        return;
    }
    let act = EARS.lock().unwrap().get_or_insert_default().update(battery::worn(data));
    let Some(act) = act else { return };
    std::thread::spawn(move || {
        audio::init_com();
        let needle = NEEDLE.get().expect("set in run");
        let here = audio::endpoints().map(|all| audio::playing_here(&all, needle)).unwrap_or(false);
        let done = here
            && match act {
                Act::Pause => media::pause(),
                Act::Resume => media::resume(),
            }
            .unwrap_or(false);
        if act == Act::Pause && !done {
            if let Some(ears) = EARS.lock().unwrap().as_mut() {
                ears.forget_pause();
            }
        }
    });
}

unsafe fn mute_mics(hwnd: HWND) {
    let text = match media::toggle_mic_mute() {
        Ok(muted) => {
            MIC_MUTED.store(muted, Ordering::SeqCst);
            if muted { "Microphone muted." } else { "Microphone on." }.to_string()
        }
        Err(e) => e.message(),
    };
    notify(hwnd, NIM_MODIFY, Some(&text));
}

unsafe fn tick(hwnd: HWND) {
    apply_settings(hwnd);
    let warning = battery::latest()
        .and_then(|levels| LOW.lock().unwrap().get_or_insert_default().update(&levels, settings().low_battery));
    notify(hwnd, NIM_MODIFY, warning.as_deref());
}

fn copy_into(target: &mut [u16], text: &str) {
    let max = target.len() - 1;
    for (slot, unit) in target[..max].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
}

unsafe fn notify(hwnd: HWND, action: NOTIFY_ICON_MESSAGE, balloon: Option<&str>) {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        // Resource 1 is the icon embedded by build.rs.
        hIcon: GetModuleHandleW(None)
            .and_then(|m| LoadIconW(Some(m.into()), PCWSTR(1 as *const u16)))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default(),
        ..Default::default()
    };
    let mut tip = format!("PodSwitch ({})", settings().switch);
    if let Some(levels) = battery::latest() {
        tip = format!("{tip}\n{}", battery::describe(&levels));
    }
    if MIC_MUTED.load(Ordering::SeqCst) {
        tip.push_str("\nMic muted");
    }
    copy_into(&mut data.szTip, &tip);
    if let Some(text) = balloon {
        data.uFlags |= NIF_INFO;
        copy_into(&mut data.szInfoTitle, "PodSwitch");
        copy_into(&mut data.szInfo, text);
    }
    let _ = Shell_NotifyIconW(action, &data);
}

/// Bluetooth takes seconds, so the work runs off the window thread.
fn start(hwnd: HWND, action: Action) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let window = hwnd.0 as isize;
    std::thread::spawn(move || {
        audio::init_com();
        let needle = NEEDLE.get().expect("set in run");
        let release = match action {
            Action::Connect => false,
            Action::Release => true,
            Action::Toggle => audio::endpoints().map(|all| audio::playing_here(&all, needle)).unwrap_or(false),
        };
        let result = if release {
            audio::release(needle).map(|()| "Released. Pick them up on your iPhone.")
        } else {
            audio::connect(needle).map(|()| "AirPods are on this PC.")
        };
        *MESSAGE.lock().unwrap() = match result {
            Ok(text) => text.to_string(),
            Err(text) => text,
        };
        unsafe {
            let _ = PostMessageW(Some(HWND(window as *mut _)), WM_DONE, WPARAM(0), LPARAM(0));
        }
    });
}

fn starts_with_windows() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE, RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

fn toggle_startup() {
    unsafe {
        if starts_with_windows() {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
        } else if let Ok(exe) = std::env::current_exe() {
            let value: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain(Some(0)).collect();
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                RUN_VALUE,
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                (value.len() * 2) as u32,
            );
        }
    }
}

unsafe fn show_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let levels = battery::latest().map_or_else(|| "Battery: open the case lid".to_string(), |b| battery::describe(&b));
    let levels: Vec<u16> = levels.encode_utf16().chain(Some(0)).collect();
    let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, PCWSTR(levels.as_ptr()));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, ID_CONNECT, w!("Use on this PC"));
    let _ = AppendMenuW(menu, MF_STRING, ID_RELEASE, w!("Release to iPhone"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let tick_if = |on: bool| if on { MF_CHECKED } else { MF_UNCHECKED };
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, ID_PLAY, w!("Play / pause"));
    let _ = AppendMenuW(menu, MF_STRING, ID_NEXT, w!("Next track"));
    let _ = AppendMenuW(menu, MF_STRING, ID_PREVIOUS, w!("Previous track"));
    let _ = AppendMenuW(menu, MF_STRING | tick_if(MIC_MUTED.load(Ordering::SeqCst)), ID_MUTE, w!("Mute microphone"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING | tick_if(settings().autopause), ID_AUTOPAUSE, w!("Pause when a bud comes out"));
    let _ = AppendMenuW(menu, MF_STRING, ID_SETTINGS, w!("Settings (hotkeys)..."));
    let checked = if starts_with_windows() { MF_CHECKED } else { MF_UNCHECKED };
    let _ = AppendMenuW(menu, MF_STRING | checked, ID_STARTUP, w!("Start with Windows"));
    let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quit"));
    let mut point = POINT::default();
    let _ = GetCursorPos(&mut point);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, None, hwnd, None);
    let _ = DestroyMenu(menu);
}

unsafe extern "system" fn wndproc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_TIMER => tick(hwnd),
        WM_HOTKEY if wparam.0 as i32 == HOTKEY_MUTE => mute_mics(hwnd),
        WM_HOTKEY => start(hwnd, Action::Toggle),
        WM_TRAY => match lparam.0 as u32 {
            WM_LBUTTONUP => start(hwnd, Action::Toggle),
            WM_RBUTTONUP => show_menu(hwnd),
            _ => {}
        },
        WM_COMMAND => match wparam.0 & 0xffff {
            ID_CONNECT => start(hwnd, Action::Connect),
            ID_RELEASE => start(hwnd, Action::Release),
            ID_STARTUP => toggle_startup(),
            ID_PLAY => media::press(VK_MEDIA_PLAY_PAUSE),
            ID_NEXT => media::press(VK_MEDIA_NEXT_TRACK),
            ID_PREVIOUS => media::press(VK_MEDIA_PREV_TRACK),
            ID_MUTE => mute_mics(hwnd),
            ID_AUTOPAUSE => {
                let mut c = settings();
                c.autopause = !c.autopause;
                config::save(&c);
                apply_settings(hwnd);
            }
            ID_SETTINGS => {
                let _ = std::process::Command::new("notepad.exe").arg(config::path()).spawn();
            }
            ID_QUIT => PostQuitMessage(0),
            _ => {}
        },
        WM_DONE => {
            let text = MESSAGE.lock().unwrap().clone();
            notify(hwnd, NIM_MODIFY, Some(&text));
            BUSY.store(false, Ordering::SeqCst);
        }
        // Explorer restarted: put the icon back.
        m if Some(&m) == TASKBAR_CREATED.get() => notify(hwnd, NIM_ADD, None),
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    LRESULT(0)
}
