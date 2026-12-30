//! The bubble Windows shows when the volume or brightness changes. Volume keys never get as far as Windows,
//! but a touchpad gesture, headset button, or laptop brightness key does, and then both the bubble and the pill
//! would have something to say.
use std::time::{Duration, Instant};

/// Windows uses the same window for the volume, the brightness, and more. It is ours when one of them
/// changed at the same time.
const TOGETHER: Duration = Duration::from_millis(400);
/// A gesture goes on for a while, and at its end, all the way up or down, nothing changes any more.
pub const GOES_ON: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Volume,
    Brightness,
}

/// Which arrives first — the value change or the Windows bubble — is up to chance, so both are remembered.
#[derive(Debug, Default)]
pub struct Bubble {
    volume: Option<Instant>,
    brightness: Option<Instant>,
    window: Option<Instant>,
    /// Which kind last took over, and when.
    taken: Option<(Kind, Instant)>,
}
impl Bubble {
    /// The volume has changed. `true` when the pill should say so, and not Windows.
    pub fn volume(&mut self, now: Instant) -> bool {
        self.volume = Some(now);
        self.take(now, Kind::Volume)
    }
    /// The brightness has changed. `true` when the pill should say so, and not Windows.
    pub fn brightness(&mut self, now: Instant) -> bool {
        self.brightness = Some(now);
        self.take(now, Kind::Brightness)
    }
    /// Whether volume changed right before this moment.
    pub fn volume_recent(&self, now: Instant) -> bool {
        within(self.volume, now, TOGETHER)
    }
    /// Windows has shown its window. Returns which kind it belongs to, if any.
    pub fn window(&mut self, now: Instant) -> Option<Kind> {
        self.window = Some(now);
        // Switching controls quickly can leave both timestamps warm.
        if !within(self.volume.max(self.brightness), now, TOGETHER) {
            return self.ongoing(now);
        }
        let kind = if self.brightness > self.volume { Kind::Brightness } else { Kind::Volume };
        self.taken = Some((kind, now));
        Some(kind)
    }
    /// Keep the active kind alive when a repeat hits 0% or 100% and the value stops changing.
    pub fn ongoing(&mut self, now: Instant) -> Option<Kind> {
        let (k, t) = self.taken?;
        within(Some(t), now, GOES_ON).then(|| {
            self.taken = Some((k, now));
            k
        })
    }
    fn take(&mut self, now: Instant, kind: Kind) -> bool {
        let same_ongoing = matches!(self.taken, Some((k, t)) if k == kind && within(Some(t), now, GOES_ON));
        let ours = within(self.window, now, TOGETHER) || same_ongoing;
        if ours {
            self.taken = Some((kind, now));
        }
        ours
    }
}
fn within(t: Option<Instant>, now: Instant, d: Duration) -> bool {
    t.is_some_and(|t| now.saturating_duration_since(t) <= d)
}

/// Whether the window that has just opened, and that nobody can see yet, is about the brightness, so that the pill says it. A
/// brightness that changes by itself has no window. `told`: how long ago it has changed, `taken`: how long ago the pill last
/// said so, `ends`: it can go no further. `size` is that of the window at 100 % scaling.
pub fn brightness(told: Option<Duration>, taken: Option<Duration>, ends: bool, size: (f32, f32)) -> bool {
    let within = |t: Option<Duration>, d| t.is_some_and(|t| t <= d);
    // With a slider and nothing else. Of a key at one of the two ends nothing is heard, but the window is there.
    let slider = (160.0..=220.0).contains(&size.0) && (55.0..=67.0).contains(&size.1);
    within(told, TOGETHER) || slider && (ends || within(taken, GOES_ON))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_brightness_stays_unseen() {
        let (slider, other) = ((192.0, 61.0), (260.0, 61.0));
        let ago = |ms| Some(Duration::from_millis(ms));
        assert!(brightness(ago(20), None, false, slider));
        assert!(brightness(ago(5000), None, true, slider), "a key at the end");
        assert!(brightness(ago(900), ago(900), false, slider), "one after the other");
        assert!(!brightness(ago(5000), ago(5000), false, slider), "the volume");
        for ends in [true, false] {
            assert!(!brightness(None, None, ends, other), "flight mode");
        }
    }
    fn at(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn whichever_comes_first() {
        let t = Instant::now();
        let mut b = Bubble::default();
        assert!(!b.volume(t) && b.window(at(t, 40)) == Some(Kind::Volume));
        let mut b = Bubble::default();
        assert!(b.window(t).is_none() && b.volume(at(t, 40)));
        let mut b = Bubble::default();
        assert!(!b.brightness(t) && b.window(at(t, 40)) == Some(Kind::Brightness));
        let mut b = Bubble::default();
        assert!(b.window(t).is_none() && b.brightness(at(t, 40)));
    }
    /// A program that sets the volume or brightness by itself has no bubble, and unrelated bubbles stay native.
    #[test]
    fn one_without_the_other() {
        let t = Instant::now();
        let mut b = Bubble::default();
        assert!(!b.volume(t) && !b.volume(at(t, 100)));
        assert!(!b.brightness(at(t, 150)));
        assert!(b.window(at(t, 2000)).is_none() && b.window(at(t, 2100)).is_none());
    }
    #[test]
    fn a_gesture_that_goes_on() {
        let t = Instant::now();
        let mut b = Bubble::default();
        b.window(t);
        // Windows shows its window once, and the volume changes many times.
        assert!((0..20).all(|i| b.volume(at(t, 20 + i * 300))));
        // As loud as it gets: only the window comes back.
        assert_eq!(b.window(at(t, 6500)), Some(Kind::Volume));
        assert!(b.window(at(t, 8500)).is_none(), "that is something else");
    }
    #[test]
    fn newest_control_wins_and_a_late_brightness_event_survives_a_hidden_window() {
        let t = Instant::now();
        let mut b = Bubble::default();
        assert!(!b.volume(t));
        assert!(!b.brightness(at(t, 35)));
        assert_eq!(b.window(at(t, 40)), Some(Kind::Brightness));
        assert!(b.volume(at(t, 70)));
        assert_eq!(b.window(at(t, 75)), Some(Kind::Volume));
        assert!(b.brightness(at(t, 110)));
        assert_eq!(b.window(at(t, 115)), Some(Kind::Brightness));
        assert!(b.brightness(at(t, 620)), "a held key may have no further window");
    }
    #[test]
    fn brightness_switches_cleanly_after_volume() {
        let t = Instant::now();
        let mut b = Bubble::default();
        assert!(!b.volume(t));
        assert_eq!(b.window(at(t, 20)), Some(Kind::Volume));
        // Brightness key pressed 500 ms later while volume's GOES_ON is still warm.
        assert_eq!(b.window(at(t, 520)), Some(Kind::Volume));
        assert!(b.brightness(at(t, 525)));
        // Hitting 100% brightness continues as Brightness, not Volume.
        assert_eq!(b.window(at(t, 1000)), Some(Kind::Brightness));
        // Unrelated volume change after the bubble window does not hijack brightness.
        assert!(!b.volume(at(t, 1500)));
    }
}
