//! Settings in %APPDATA%\PodSwitch\config.txt.

use std::path::PathBuf;

pub const MOD_ALT: u32 = 1;
pub const MOD_CTRL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hotkey {
    pub modifiers: u32,
    pub key: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub switch: String,
    pub mute: String,
    pub autopause: bool,
    pub low_battery: u8,
}

impl Default for Config {
    fn default() -> Self {
        Config { switch: "Ctrl+Alt+A".into(), mute: "Ctrl+Alt+M".into(), autopause: true, low_battery: 20 }
    }
}

/// Reads text such as "Ctrl+Shift+F9". A letter or digit needs a modifier.
pub fn parse_hotkey(text: &str) -> Option<Hotkey> {
    let mut modifiers = 0;
    let mut key = None;
    for part in text.split('+').map(|p| p.trim().to_ascii_uppercase()) {
        match part.as_str() {
            "CTRL" => modifiers |= MOD_CTRL,
            "ALT" => modifiers |= MOD_ALT,
            "SHIFT" => modifiers |= MOD_SHIFT,
            "WIN" => modifiers |= MOD_WIN,
            p if key.is_some() || p.is_empty() => return None,
            p if p.len() == 1 && p.as_bytes()[0].is_ascii_alphanumeric() => key = Some(u32::from(p.as_bytes()[0])),
            p => {
                let n: u32 = p.strip_prefix('F')?.parse().ok()?;
                if !(1..=24).contains(&n) {
                    return None;
                }
                key = Some(0x70 + n - 1); // VK_F1
            }
        }
    }
    let key = key?;
    let function_key = key >= 0x70;
    (modifiers != 0 || function_key).then_some(Hotkey { modifiers, key })
}

pub fn parse(text: &str) -> Config {
    let mut config = Config::default();
    for line in text.lines() {
        let Some((name, value)) = line.split_once('=') else { continue };
        let value = value.trim();
        match name.trim() {
            "switch" => config.switch = value.into(),
            "mute" => config.mute = value.into(),
            "autopause" => config.autopause = !value.eq_ignore_ascii_case("off"),
            "low_battery" => config.low_battery = value.parse().unwrap_or(config.low_battery),
            _ => {}
        }
    }
    config
}

pub fn render(c: &Config) -> String {
    format!(
        "# Save this file and PodSwitch picks up the change in a few seconds.\n\
         # Hotkeys: Ctrl, Alt, Shift, Win plus a letter, digit or F1-F24.\n\
         switch={}\nmute={}\n\
         # on or off\nautopause={}\n\
         # warn at this percent, 0 to turn off\nlow_battery={}\n",
        c.switch,
        c.mute,
        if c.autopause { "on" } else { "off" },
        c.low_battery
    )
}

pub fn path() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("PodSwitch").join("config.txt")
}

pub fn load() -> Config {
    std::fs::read_to_string(path()).map(|t| parse(&t)).unwrap_or_default()
}

pub fn save(config: &Config) {
    let file = path();
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, render(config));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys() {
        assert_eq!(parse_hotkey("Ctrl+Alt+A"), Some(Hotkey { modifiers: MOD_CTRL | MOD_ALT, key: 65 }));
        assert_eq!(parse_hotkey("f9"), Some(Hotkey { modifiers: 0, key: 0x78 }));
        for bad in ["A", "Ctrl+", "Ctrl+Alt", "Ctrl+A+B", "Ctrl+F25", "Hyper+A"] {
            assert_eq!(parse_hotkey(bad), None, "{bad}");
        }
    }

    #[test]
    fn file_round_trips() {
        let c = Config { switch: "Win+F8".into(), mute: "Ctrl+M".into(), autopause: false, low_battery: 15 };
        assert_eq!(parse(&render(&c)), c);
        assert_eq!(parse("junk"), Config::default());
    }
}
