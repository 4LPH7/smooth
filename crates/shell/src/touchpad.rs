//! Continuous three-finger switching. Whole steps choose windows. The remaining
//! distance moves the outline, without making a small wobble change the choice.
use smooth_platform::{keys, util, Post};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::Input::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swipe {
    Start(bool),
    Step(i32, i32),
    /// Signed hundredths of a card from the current selection, in physical directions.
    Position(i8, i8),
    Release,
    Cancel,
}

// The same swipe also produces a Windows shortcut, sometimes after lift.
static LAST_THREE: AtomicU64 = AtomicU64::new(0);

pub fn recent() -> bool {
    let last = LAST_THREE.load(Relaxed);
    last != 0 && unsafe { GetTickCount64() }.saturating_sub(last) < 500
}

fn configured() -> bool {
    // Only opt in on the two horizontal gestures explicitly mapped to Smooth.
    let get = |key| util::reg_u32(HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad", key);
    get("ThreeFingerLeft") == Some(65535) && get("ThreeFingerRight") == Some(65535) && get("ThreeFingerLeftKeyParams") == Some(0x760005) && get("ThreeFingerRightKeyParams") == Some(0x770005)
}

#[derive(Default)]
enum Motion {
    #[default]
    Idle,
    Pending(f32, f32),
    Tracking(f32, f32),
    Ignore,
}

impl Motion {
    // Roughly 6 mm per card on a 127 × 79 mm touchpad.
    const COLUMN: f32 = 0.050;
    const ROW: f32 = 0.080;

    fn position(&self, x: f32, y: f32) -> (i8, i8) {
        let Self::Tracking(cx, cy) = *self else { return (0, 0) };
        let axis = |distance: f32, pitch: f32| {
            let p = (100.0 * distance / pitch).round() as i8;
            if p.unsigned_abs() <= 8 {
                0
            } else {
                p
            }
        };
        (axis(x - cx, Self::COLUMN), axis(y - cy, Self::ROW))
    }

    // Coordinates are fractions of the pad, independent of display DPI.
    fn update(&mut self, fingers: usize, x: f32, y: f32) -> Option<Swipe> {
        if fingers != 3 {
            let active = matches!(self, Self::Tracking(..));
            *self = if fingers > 3 { Self::Ignore } else { Self::Idle };
            return active.then_some(if fingers > 3 { Swipe::Cancel } else { Swipe::Release });
        }
        match *self {
            Self::Idle => *self = Self::Pending(x, y),
            Self::Ignore => {}
            Self::Pending(start_x, start_y) => {
                let (dx, dy) = (x - start_x, y - start_y);
                // A vertical start belongs to Task View or Show Desktop.
                if dy.abs() > Self::ROW * 0.6 && dy.abs() > dx.abs() * 1.35 {
                    *self = Self::Ignore;
                } else if dx.abs() >= Self::COLUMN * 0.6 && dx.abs() * 1.35 > dy.abs() {
                    *self = Self::Tracking(x, y);
                    return Some(Swipe::Start(dx < 0.0));
                }
            }
            Self::Tracking(ref mut at_x, ref mut at_y) => {
                // Leave a dead zone around each card. Preserve overshoot on fast
                // swipes so a single report can cross more than one card.
                let step = |at: &mut f32, value: f32, pitch: f32| {
                    let d = (value - *at) / pitch;
                    let n = (d.abs() + 0.30).floor() as i32 * d.signum() as i32;
                    *at += n as f32 * pitch;
                    n
                };
                let dx = step(at_x, x, Self::COLUMN);
                let dy = step(at_y, y, Self::ROW);
                // Discard only small cross-axis drift when landing on a card.
                // Keep deliberate diagonal travel and fast-swipe overshoot.
                if dx != 0 && dy == 0 && (y - *at_y).abs() < Self::ROW * 0.30 {
                    *at_y = y;
                }
                if dy != 0 && dx == 0 && (x - *at_x).abs() < Self::COLUMN * 0.30 {
                    *at_x = x;
                }
                if dx != 0 || dy != 0 {
                    return Some(Swipe::Step(dx, dy));
                }
            }
        }
        None
    }
}

const CONTACT_COUNT: u16 = 0x54;
const CONFIDENCE: u16 = 0x47;
const PAGE: u16 = HID_USAGE_PAGE_DIGITIZER;

#[derive(Default)]
pub struct Pad {
    device: Option<Device>,
    motion: Motion,
    position: (i8, i8),
}

impl Pad {
    pub fn register(window: HWND) -> Option<Self> {
        if !configured() {
            return None;
        }
        let pad = RAWINPUTDEVICE { usUsagePage: PAGE, usUsage: HID_USAGE_DIGITIZER_TOUCH_PAD, dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY, hwndTarget: window };
        unsafe { RegisterRawInputDevices(&[pad], size_of::<RAWINPUTDEVICE>() as u32) }.ok()?;
        Some(Self::default())
    }

    fn cancel(&mut self, post: &Post<Swipe>) {
        self.position = (0, 0);
        if matches!(std::mem::take(&mut self.motion), Motion::Tracking(..)) {
            post(Swipe::Cancel);
        }
    }

    pub fn disconnect(&mut self, handle: LPARAM, post: &Post<Swipe>) {
        if self.device.as_ref().is_some_and(|d| d.handle.0 as isize == handle.0) {
            self.device = None;
            self.cancel(post);
        }
    }

    pub fn input(&mut self, raw: LPARAM, post: &Post<Swipe>) {
        if !keys::ALT_TAB.load(Relaxed) {
            self.cancel(post);
            return;
        }
        // Aligned storage, no per-frame allocations. GetRawInputData fails if
        // the complete batch does not fit, so never parse a truncated report.
        let mut buf = [0u64; 512];
        let mut size = size_of_val(&buf) as u32;
        let ptr = buf.as_mut_ptr();
        let n = unsafe { GetRawInputData(HRAWINPUT(raw.0 as _), RID_INPUT, Some(ptr.cast()), &mut size, size_of::<RAWINPUTHEADER>() as u32) } as usize;
        let offset = std::mem::offset_of!(RAWINPUT, data) + std::mem::offset_of!(RAWHID, bRawData);
        if n <= offset || n > size_of_val(&buf) {
            return;
        }
        let packet = unsafe { &*ptr.cast::<RAWINPUT>() };
        if packet.header.dwType != RIM_TYPEHID.0 {
            return;
        }
        let handle = packet.header.hDevice;
        if self.device.as_ref().is_none_or(|d| d.handle != handle) {
            self.device = Device::new(handle);
        }
        let Some(device) = &mut self.device else { return };
        let hid = unsafe { packet.data.hid };
        let len = hid.dwSizeHid as usize;
        if len == 0 || hid.dwCount as usize > (n - offset) / len {
            return;
        }
        let bytes = unsafe { std::slice::from_raw_parts_mut(ptr.cast::<u8>().add(offset), n - offset) };
        for report in bytes.chunks_exact_mut(len).take(hid.dwCount as usize) {
            let Some((fingers, x, y)) = device.frame(report) else { continue };
            if fingers == 3 || matches!(self.motion, Motion::Tracking(..)) {
                LAST_THREE.store(unsafe { GetTickCount64() }, Relaxed);
            }
            let event = self.motion.update(fingers, x, y);
            if let Some(event) = event {
                post(event);
            }
            if !matches!(self.motion, Motion::Tracking(..)) {
                self.position = (0, 0);
                continue;
            }
            let (dx, dy) = self.motion.position(x, y);
            // Ignore sensor noise when resting. Never coalesce a card crossing.
            if dx.abs_diff(self.position.0) >= 2 || dy.abs_diff(self.position.1) >= 2 || matches!(event, Some(Swipe::Step(..))) {
                self.position = (dx, dy);
                post(Swipe::Position(dx, dy));
            }
        }
    }
}

struct Device {
    handle: HANDLE,
    descriptor: Vec<u64>,
    links: Vec<u16>,
    width: f32,
    height: f32,
    remaining: usize,
    sum: (f32, f32),
}

impl Device {
    fn new(handle: HANDLE) -> Option<Self> {
        let mut size = 0;
        unsafe {
            GetRawInputDeviceInfoW(Some(handle), RIDI_PREPARSEDDATA, None, &mut size);
            if !(1..=65536).contains(&size) {
                return None;
            }
            let mut descriptor = vec![0u64; (size as usize).div_ceil(8)];
            if GetRawInputDeviceInfoW(Some(handle), RIDI_PREPARSEDDATA, Some(descriptor.as_mut_ptr().cast()), &mut size) == u32::MAX {
                return None;
            }
            let data = PHIDP_PREPARSED_DATA(descriptor.as_ptr() as isize);
            let axis = |usage| {
                let mut caps = [HIDP_VALUE_CAPS::default(); 8];
                let mut count = caps.len() as u16;
                HidP_GetSpecificValueCaps(HidP_Input, Some(HID_USAGE_PAGE_GENERIC), None, Some(usage), caps.as_mut_ptr(), &mut count, data).ok().ok()?;
                Some(caps[..count as usize].iter().filter(|c| c.LinkUsage == HID_USAGE_DIGITIZER_FINGER).copied().collect::<Vec<_>>())
            };
            let xs = axis(HID_USAGE_GENERIC_X)?;
            let ys = axis(HID_USAGE_GENERIC_Y)?;
            let width = xs.first()?.LogicalMax as f32;
            let height = ys.first()?.LogicalMax as f32;
            if width <= 0.0 || height <= 0.0 {
                return None;
            }
            let mut links: Vec<_> = xs.iter().map(|c| c.LinkCollection).collect();
            links.sort_unstable();
            links.dedup();
            Some(Self { handle, descriptor, links, width, height, remaining: 0, sum: (0., 0.) })
        }
    }

    /// Parallel reports contain several fingers. A hybrid pad sends the count
    /// once, then the rest of that frame in reports whose count is zero.
    fn frame(&mut self, report: &mut [u8]) -> Option<(usize, f32, f32)> {
        let data = PHIDP_PREPARSED_DATA(self.descriptor.as_ptr() as isize);
        let value = |page, link, usage, bytes: &[u8]| {
            let mut v = 0;
            unsafe { HidP_GetUsageValue(HidP_Input, page, link, usage, &mut v, data, bytes) }.ok().ok()?;
            Some(v)
        };
        let count = value(PAGE, None, CONTACT_COUNT, report)? as usize;
        if count > 0 {
            self.remaining = 0;
            if count != 3 {
                return Some((count, 0., 0.));
            }
            self.remaining = count;
            self.sum = (0., 0.);
        }
        if self.remaining == 0 {
            return None;
        }
        for &link in &self.links {
            let mut flags = [0u16; 16];
            let mut n = flags.len() as u32;
            unsafe { HidP_GetUsages(HidP_Input, PAGE, Some(link), flags.as_mut_ptr(), &mut n, data, report) }.ok().ok()?;
            let flags = &flags[..n as usize];
            if !flags.contains(&HID_USAGE_DIGITIZER_TIP_SWITCH) {
                self.remaining = 0;
                return Some((0, 0., 0.));
            }
            if !flags.contains(&CONFIDENCE) {
                self.remaining = 0;
                return Some((4, 0., 0.));
            }
            self.sum.0 += value(HID_USAGE_PAGE_GENERIC, Some(link), HID_USAGE_GENERIC_X, report)? as f32;
            self.sum.1 += value(HID_USAGE_PAGE_GENERIC, Some(link), HID_USAGE_GENERIC_Y, report)? as f32;
            self.remaining -= 1;
            if self.remaining == 0 {
                return Some((3, self.sum.0 / (3. * self.width), self.sum.1 / (3. * self.height)));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn position_follows_partial_travel_and_rebases_at_a_crossing() {
        let mut m = Motion::Tracking(0.5, 0.5);
        assert_eq!(m.position(0.502, 0.496), (0, 0));
        assert_eq!(m.update(3, 0.52, 0.48), None);
        assert_eq!(m.position(0.52, 0.48), (40, -25));
        assert_eq!(m.update(3, 0.538, 0.5), Some(Swipe::Step(1, 0)));
        assert_eq!(m.position(0.538, 0.5), (-24, 0));
        assert_eq!(m.update(3, 0.55, 0.5), None);
        assert_eq!(m.position(0.55, 0.5), (0, 0));
    }
    #[test]
    fn one_hold_can_cross_rows_reverse_and_commit_once() {
        let mut m = Motion::default();
        assert_eq!(m.update(3, 0.30, 0.30), None);
        assert_eq!(m.update(3, 0.35, 0.31), Some(Swipe::Start(false)));
        assert_eq!(m.update(3, 0.45, 0.31), Some(Swipe::Step(2, 0)));
        assert_eq!(m.update(3, 0.45, 0.47), Some(Swipe::Step(0, 2)));
        assert_eq!(m.update(3, 0.40, 0.39), Some(Swipe::Step(-1, -1)));
        assert_eq!(m.update(3, 0.41, 0.38), None);
        assert_eq!(m.update(2, 0., 0.), Some(Swipe::Release));
        assert_eq!(m.update(0, 0., 0.), None);
    }
    #[test]
    fn short_swipes_ignore_jitter_and_gradual_sideways_drift() {
        let mut m = Motion::default();
        assert_eq!(m.update(3, 0.30, 0.30), None);
        assert_eq!(m.update(3, 0.32, 0.30), None);
        assert_eq!(m.update(3, 0.332, 0.30), Some(Swipe::Start(false)));
        assert_eq!(m.update(3, 0.369, 0.31), Some(Swipe::Step(1, 0)));
        assert_eq!(m.update(3, 0.365, 0.31), None);
        for (x, y) in [(0.42, 0.33), (0.47, 0.35), (0.52, 0.37)] {
            assert_eq!(m.update(3, x, y), Some(Swipe::Step(1, 0)));
        }
        assert_eq!(m.update(3, 0.52, 0.43), Some(Swipe::Step(0, 1)));
        assert_eq!(m.update(3, 0.52, 0.38), Some(Swipe::Step(0, -1)));
        assert_eq!(m.update(3, 0.48, 0.38), Some(Swipe::Step(-1, 0)));
        assert_eq!(m.update(0, 0., 0.), Some(Swipe::Release));
    }
    #[test]
    fn a_tap_vertical_gesture_or_fourth_finger_cannot_select_a_window() {
        let mut m = Motion::default();
        for (n, x, y) in [(3, 0.5, 0.5), (3, 0.51, 0.52), (0, 0., 0.), (3, 0.5, 0.5), (3, 0.49, 0.3), (3, 0.3, 0.3), (0, 0., 0.)] {
            assert_eq!(m.update(n, x, y), None);
        }
        m.update(3, 0.5, 0.5);
        assert_eq!(m.update(3, 0.42, 0.5), Some(Swipe::Start(true)));
        assert_eq!(m.update(4, 0., 0.), Some(Swipe::Cancel));
        assert_eq!(m.update(0, 0., 0.), None);
    }
}
