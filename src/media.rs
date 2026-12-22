//! Media keys, pause and resume, and microphone mute.

use windows::core::Result;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Sessions,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub fn press(key: VIRTUAL_KEY) {
    let input = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } },
    };
    let both = [input(KEYBD_EVENT_FLAGS(0)), input(KEYEVENTF_KEYUP)];
    unsafe {
        SendInput(&both, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Pauses the current player. True only if it was actually playing.
pub fn pause() -> Result<bool> {
    let session = Sessions::RequestAsync()?.get()?.GetCurrentSession()?;
    if session.GetPlaybackInfo()?.PlaybackStatus()? != Status::Playing {
        return Ok(false);
    }
    session.TryPauseAsync()?.get()
}

pub fn resume() -> Result<bool> {
    Sessions::RequestAsync()?.get()?.GetCurrentSession()?.TryPlayAsync()?.get()
}

fn microphones() -> Result<Vec<IAudioEndpointVolume>> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let list = en.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
        (0..list.GetCount()?).map(|i| list.Item(i)?.Activate(CLSCTX_ALL, None)).collect()
    }
}

/// Mutes every microphone, or unmutes them if all are muted already.
/// Returns true when they end up muted.
pub fn toggle_mic_mute() -> Result<bool> {
    let mics = microphones()?;
    if mics.is_empty() {
        return Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "No microphone found."));
    }
    let mut mute = false;
    for mic in &mics {
        mute |= !unsafe { mic.GetMute()? }.as_bool();
    }
    for mic in &mics {
        unsafe { mic.SetMute(mute, std::ptr::null())? };
    }
    Ok(mute)
}
