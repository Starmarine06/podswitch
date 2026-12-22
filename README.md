# PodSwitch

<img src="assets/icon-512.png" width="96" align="right" alt="PodSwitch icon">

Move your AirPods between your Windows PC and your phone with one click. No more digging through Bluetooth settings.

One file. No installer, no extra DLLs, nothing to set up.

## Get it

1. Download `podswitch.exe` from the [latest release](../../releases/latest).
2. Double-click it. A tray icon appears (check the `^` overflow arrow if you don't see it).
3. Done.

Windows may show a SmartScreen warning because the exe isn't code-signed. Click **More info**, then **Run anyway**.

## Use it

| Do this | What happens |
|---|---|
| Left-click the tray icon | Toggles: pulls your AirPods to the PC, or releases them to your phone |
| `Ctrl+Alt+A` | Same toggle, from anywhere |
| `Ctrl+Alt+M` | Mutes or unmutes every microphone |
| Right-click the tray icon | Battery, connect / release, media keys, settings, start with Windows, quit |

Other things it does:

- Shows left bud, right bud and case battery in the tooltip and menu.
- Pauses your music when you pull a bud out and resumes when it's back.
- Warns you when a bud hits 20% battery.
- Keeps your normal microphone selected so audio stays stereo instead of dropping to call quality.

## Requirements

- Windows 10 or 11, 64-bit
- AirPods already paired with the PC once (Settings > Bluetooth & devices)
- A Bluetooth LE adapter for battery and ear detection. Switching works without it.

## Settings

Right-click the tray icon, then **Settings (hotkeys)...**. It opens a small text file at `%APPDATA%\PodSwitch\config.txt`:

```
switch=Ctrl+Alt+A
mute=Ctrl+Alt+M
autopause=on
low_battery=20
```

Save the file and changes apply within a few seconds. Hotkeys are Ctrl, Alt, Shift or Win plus a letter, digit or F1-F24.

Using other earbuds? Set the environment variable `PODSWITCH_DEVICE` to part of the device name, e.g. `Buds`. The default is `AirPods`.

## Command line

The same exe works from a terminal:

```
podswitch status     list audio devices and AirPods state
podswitch battery    listen 20 seconds and print battery levels
podswitch mute       toggle microphone mute
podswitch connect    pull AirPods to this PC
podswitch release    let go of AirPods
```

## Uninstall

Untick **Start with Windows** in the tray menu, choose **Quit**, delete the exe. Optionally delete `%APPDATA%\PodSwitch`.

## Build from source

```
cargo build --release
```

The result is `target\release\podswitch.exe`. Needs Rust (MSVC toolchain). Run `cargo test` for the tests.

## Good to know

- Releasing works by asking Windows' Bluetooth driver to disconnect. Your phone then needs to grab the AirPods (open the case near it or pick them in its Bluetooth list). Apple doesn't let a PC force that.
- Not affiliated with Apple. AirPods is a trademark of Apple Inc.
- Uses an undocumented Windows audio interface to change the default device, the same one the Sound control panel uses.

## License

MIT. See [LICENSE](LICENSE).
