//! Battery levels from the proximity message AirPods broadcast over Bluetooth LE.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::Result;
use windows::Devices::Bluetooth::Advertisement::*;
use windows::Foundation::TypedEventHandler;
use windows::Storage::Streams::DataReader;

const APPLE: u16 = 0x004c;
/// Ignore weak signals so a stranger's AirPods across the room don't show up.
const MIN_RSSI: i16 = -70;
const FRESH: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Level {
    pub percent: Option<u8>,
    pub charging: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Battery {
    pub left: Level,
    pub right: Level,
    pub case: Level,
}

static LATEST: Mutex<Option<(Battery, i16, Instant)>> = Mutex::new(None);

/// `data` is Apple's manufacturer data, without the company id.
pub fn parse(data: &[u8]) -> Option<Battery> {
    if data.len() < 8 || data[0] != 0x07 || data[1] != 0x19 {
        return None;
    }
    // The pod that is broadcasting puts itself first, so the order can swap.
    let flipped = data[5] & 0x20 == 0;
    let (high, low) = (data[6] >> 4, data[6] & 0x0f);
    let flags = data[7] >> 4;
    let (left, right) = if flipped { (high, low) } else { (low, high) };
    let (left_bit, right_bit) = if flipped { (2, 1) } else { (1, 2) };
    let level = |raw: u8, bit: u8| Level {
        percent: (raw <= 10).then(|| raw * 10),
        charging: raw <= 10 && flags & bit != 0,
    };
    Some(Battery {
        left: level(left, left_bit),
        right: level(right, right_bit),
        case: level(data[7] & 0x0f, 4),
    })
}

/// How many buds are in an ear, from a message `parse` accepted.
pub fn worn(data: &[u8]) -> u8 {
    (data[5] & 0x0a).count_ones() as u8
}

/// Keeps values the new message leaves out, such as the case while the lid is shut.
fn merge(old: Option<Battery>, new: Battery) -> Battery {
    let Some(old) = old else { return new };
    let pick = |n: Level, o: Level| if n.percent.is_some() { n } else { o };
    Battery {
        left: pick(new.left, old.left),
        right: pick(new.right, old.right),
        case: pick(new.case, old.case),
    }
}

pub fn describe(b: &Battery) -> String {
    let part = |name: &str, l: Level| match l.percent {
        Some(p) => format!("{name} {p}%{}", if l.charging { "+" } else { "" }),
        None => format!("{name} --"),
    };
    format!("{}  {}  {}", part("L", b.left), part("R", b.right), part("Case", b.case))
}

pub fn latest() -> Option<Battery> {
    let guard = LATEST.lock().unwrap();
    guard.filter(|(_, _, at)| at.elapsed() < FRESH).map(|(b, _, _)| b)
}

/// True if the message was taken to be from our pair.
fn record(data: &[u8], rssi: i16) -> bool {
    let Some(new) = parse(data) else { return false };
    if rssi < MIN_RSSI {
        return false;
    }
    let mut guard = LATEST.lock().unwrap();
    let previous = guard.filter(|(_, _, at)| at.elapsed() < FRESH);
    // A clearly weaker signal is probably someone else's pair.
    if let Some((_, strongest, at)) = previous {
        if rssi < strongest - 15 && at.elapsed() < Duration::from_secs(20) {
            return false;
        }
    }
    *guard = Some((merge(previous.map(|p| p.0), new), rssi, Instant::now()));
    true
}

/// Scans until the returned watcher is dropped. `seen` gets each message from our pair.
pub fn watch(seen: fn(&[u8], i16)) -> Result<BluetoothLEAdvertisementWatcher> {
    let watcher = BluetoothLEAdvertisementWatcher::new()?;
    watcher.Received(&TypedEventHandler::new(
        move |_, args: windows::core::Ref<BluetoothLEAdvertisementReceivedEventArgs>| {
            let args = args.ok()?;
            let rssi = args.RawSignalStrengthInDBm()?;
            for item in args.Advertisement()?.ManufacturerData()? {
                if item.CompanyId()? != APPLE {
                    continue;
                }
                let buffer = item.Data()?;
                let mut bytes = vec![0; buffer.Length()? as usize];
                DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bytes)?;
                if record(&bytes, rssi) {
                    seen(&bytes, rssi);
                }
            }
            Ok(())
        },
    ))?;
    watcher.Start()?;
    Ok(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(status: u8, pods: u8, case: u8) -> [u8; 9] {
        [0x07, 0x19, 0x01, 0x27, 0x20, status, pods, case, 0]
    }

    #[test]
    fn reads_levels_in_either_order() {
        let a = parse(&message(0x20, 0x98, 0x15)).unwrap();
        assert_eq!((a.left.percent, a.right.percent, a.case.percent), (Some(80), Some(90), Some(50)));
        assert!(a.left.charging && !a.right.charging);
        let b = parse(&message(0x00, 0x98, 0x15)).unwrap();
        assert_eq!((b.left.percent, b.right.percent), (Some(90), Some(80)));
        assert!(!b.left.charging && b.right.charging);
    }

    #[test]
    fn unknown_values_keep_the_last_reading() {
        let first = parse(&message(0x20, 0x98, 0x05)).unwrap();
        let shut = parse(&message(0x20, 0x77, 0x0f)).unwrap();
        assert_eq!(shut.case.percent, None);
        assert_eq!(merge(Some(first), shut).case.percent, Some(50));
        assert_eq!(describe(&first), "L 80%  R 90%  Case 50%");
    }

    #[test]
    fn counts_worn_buds() {
        assert_eq!(worn(&message(0x0b, 0x88, 0x8f)), 2);
        assert_eq!(worn(&message(0x03, 0x88, 0x8f)), 1);
        assert_eq!(worn(&message(0x21, 0x88, 0x8f)), 0);
    }

    #[test]
    fn other_apple_messages_are_ignored() {
        assert_eq!(parse(&[0x10, 0x05, 1, 2, 3, 4, 5, 6]), None);
    }
}
