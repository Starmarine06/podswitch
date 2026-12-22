#![windows_subsystem = "windows"]

mod audio;
mod battery;
mod config;
mod media;
mod tray;
mod wear;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let needle = std::env::var("PODSWITCH_DEVICE").unwrap_or_else(|_| "AirPods".into());
    let Some(command) = args.first() else {
        tray::run(needle);
        return;
    };

    unsafe {
        use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    audio::init_com();
    let result = match command.as_str() {
        "status" => audio::endpoints().map_err(|e| e.message()).map(|all| {
            for e in &all {
                let kind = if e.capture { "mic" } else { "out" };
                let on = if e.active { "on " } else { "off" };
                println!("{kind} {on} {}", e.name);
            }
            println!("{needle}: {:?}", audio::state(&all, &needle));
        }),
        "battery" => scan_battery(),
        "mute" => media::toggle_mic_mute()
            .map(|muted| println!("microphones muted: {muted}"))
            .map_err(|e| e.message()),
        "connect" => audio::connect(&needle),
        "release" => audio::release(&needle),
        _ => Err("usage: podswitch [status|battery|mute|connect|release]".into()),
    };
    if let Err(message) = result {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

/// Listens for 20 seconds and prints what the AirPods are broadcasting.
fn scan_battery() -> Result<(), String> {
    let watcher = battery::watch(|data, rssi| {
        if battery::parse(data).is_some() {
            let ms = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis() % 1_000_000);
            println!("{ms} {rssi} dBm  worn {}  {:02x?}", battery::worn(data), &data[..9.min(data.len())]);
        }
    })
    .map_err(|e| e.message())?;
    std::thread::sleep(std::time::Duration::from_secs(20));
    let _ = watcher.Stop();
    match battery::latest() {
        Some(b) => println!("{}", battery::describe(&b)),
        None => println!("No AirPods broadcast heard. Open the case lid near the PC."),
    }
    Ok(())
}
