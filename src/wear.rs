//! Decisions made from the broadcasts: pause or resume, and low battery.

use crate::battery::Battery;

#[derive(Debug, PartialEq)]
pub enum Act {
    Pause,
    Resume,
}

#[derive(Default)]
pub struct Ears {
    worn: Option<u8>,
    /// How many were worn when we paused.
    paused_at: Option<u8>,
}

impl Ears {
    /// Acts on the first message showing a change. Broadcasts are a second or
    /// more apart, so waiting for a second one is too slow.
    pub fn update(&mut self, count: u8) -> Option<Act> {
        let before = self.worn.replace(count)?;
        if count < before && self.paused_at.is_none() {
            self.paused_at = Some(before);
            return Some(Act::Pause);
        }
        if self.paused_at.is_some_and(|n| count >= n) {
            self.paused_at = None;
            return Some(Act::Resume);
        }
        None
    }

    /// The pause found nothing playing, so there is nothing to resume.
    pub fn forget_pause(&mut self) {
        self.paused_at = None;
    }
}

#[derive(Default)]
pub struct LowBattery {
    warned: [bool; 2],
}

impl LowBattery {
    /// Warns once per bud, and again only after it has recovered.
    pub fn update(&mut self, b: &Battery, limit: u8) -> Option<String> {
        let mut low = Vec::new();
        for (i, (name, level)) in [("Left", b.left), ("Right", b.right)].into_iter().enumerate() {
            let Some(percent) = level.percent else { continue };
            if level.charging || percent > limit.saturating_add(10) {
                self.warned[i] = false;
            } else if percent <= limit && limit > 0 && !self.warned[i] {
                self.warned[i] = true;
                low.push(format!("{name} bud at {percent}%"));
            }
        }
        (!low.is_empty()).then(|| format!("Low battery: {}", low.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battery::Level;

    #[test]
    fn pause_on_removal_resume_on_return() {
        let mut e = Ears::default();
        assert_eq!(e.update(2), None);
        assert_eq!(e.update(1), Some(Act::Pause));
        assert_eq!(e.update(0), None);
        assert_eq!(e.update(1), None);
        assert_eq!(e.update(2), Some(Act::Resume));
    }

    #[test]
    fn idle_player_is_not_resumed() {
        let mut e = Ears::default();
        e.update(2);
        assert_eq!(e.update(1), Some(Act::Pause));
        e.forget_pause();
        assert_eq!(e.update(2), None);
    }

    #[test]
    fn warns_once() {
        let level = |p| Level { percent: Some(p), charging: false };
        let b = |p| Battery { left: level(p), right: level(80), case: Level::default() };
        let mut low = LowBattery::default();
        assert_eq!(low.update(&b(20), 20).as_deref(), Some("Low battery: Left bud at 20%"));
        assert_eq!(low.update(&b(10), 20), None);
        assert_eq!(low.update(&b(90), 20), None);
        assert!(low.update(&b(20), 20).is_some());
        assert_eq!(LowBattery::default().update(&b(0), 0), None);
    }
}
