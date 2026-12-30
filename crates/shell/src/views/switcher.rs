//! Alt+Tab: live pictures of every window, numbered, filtered by typing.
use crate::state::*;
use crate::ui::*;
use smooth_core::i18n::tr;
use smooth_core::{rect, Rect};

const PAD: f32 = 16.0;
const HEAD: f32 = 32.0;
const GAP: f32 = 8.0;
pub const REST: i8 = 6;

/// Mirror the same curve around the halfway mark. Changing the selected
/// card must not move the outline when the finger hasn't moved.
/// The spots are already mirrored for RTL. Motion here is in screen space.
pub fn follow(card: Rect, panel: Rect, (x, y): (i8, i8)) -> Rect {
    let pull = |p: i8, pitch: f32| {
        let rest = REST as f32;
        let t = ((p.unsigned_abs() as f32 - rest) / (100.0 - 2.0 * rest)).clamp(0.0, 1.0);
        p.signum() as f32 * pitch * t * t * (3.0 - 2.0 * t)
    };
    let dx = pull(x, card.w + GAP);
    let dy = pull(y, card.h + GAP);
    let edge = PAD + GAP * 0.5;
    let x = dx.max(panel.x + edge - card.x).min(panel.right() - edge - card.right());
    let y = dy.max(panel.y + edge - card.y).min(panel.bottom() - edge - card.bottom());
    card.offset(x, y)
}

/// Columns and tile size for `n` windows on this screen.
fn grid(n: usize, ctx: Ctx) -> (usize, f32, f32) {
    let n = n.max(1);
    let room = (ctx.w * 0.86 - 2.0 * PAD, ctx.h * 0.74 - 2.0 * PAD);
    let tile = |cols: usize| (room.0 / cols as f32).min(330.0).min((room.1 / n.div_ceil(cols) as f32 - HEAD) * 1.6);
    // Allow a small reduction in tile width to avoid an unnecessarily tall grid.
    // E.g. nine windows on a 1920x1080 screen fit 5+4 almost as large as 3+3+3.
    let most = (1..=n.min(9)).map(tile).fold(0.0, f32::max);
    let shape = |cols: usize| {
        let rows = n.div_ceil(cols);
        let w = tile(cols);
        let wide = cols as f32 * w / (rows as f32 * (w / 1.6 + HEAD));
        let empty = (cols * rows - n) as f32 / cols as f32;
        (wide / 2.6).ln().abs() + 0.75 * empty
    };
    let cols = (1..=n.min(9)).filter(|c| tile(*c) >= most * 0.95).min_by(|a, b| shape(*a).total_cmp(&shape(*b))).unwrap_or(1);
    let w = tile(cols);
    (cols, w, w / 1.6 + HEAD)
}

/// Column and row of the `i`th of `n` windows. A last row that is not full stands in the middle.
fn cell(i: usize, n: usize, cols: usize) -> (f32, f32) {
    let row = i / cols;
    let free = cols - (n - row * cols).min(cols);
    ((i % cols) as f32 + free as f32 / 2.0, row as f32)
}

/// Derive navigation from the same grid as drawing. Several steps can arrive
/// before the first paint, and the last row may be shorter and centred.
pub fn row(n: usize, selected: usize, dy: i32, ctx: Ctx) -> usize {
    if selected >= n {
        return selected;
    }
    row_in_grid(n, selected, dy, grid(n, ctx).0)
}

fn row_in_grid(n: usize, selected: usize, dy: i32, cols: usize) -> usize {
    let (x, y) = cell(selected, n, cols);
    let to = (y as i32 + dy).clamp(0, ((n - 1) / cols) as i32) as usize * cols;
    (to..(to + cols).min(n))
        .min_by(|&a, &b| {
            let distance = |i| (cell(i, n, cols).0 - x).abs();
            distance(a).total_cmp(&distance(b))
        })
        .unwrap_or(selected)
}

/// Track each axis independently. Discard excess travel at the actual
/// row ends, so reversing after a long push never has to unwind it.
pub fn drag(n: usize, selected: usize, ctx: Ctx, rtl: bool, offset: &mut (i8, i8), (dx, dy): (i32, i32)) -> usize {
    if selected >= n {
        *offset = (0, 0);
        return selected;
    }
    let cols = grid(n, ctx).0;
    let dir = if rtl { -1 } else { 1 };
    // Clamp physical travel before choosing a card. The 46–54% band
    // prevents selection chatter without holding back the outline.
    let axis = |distance: i32, at: usize, end: usize| {
        let d = distance.clamp(-(at as i32) * 100, (end - at) as i32 * 100);
        let steps = d.signum() * ((d.abs() + 46) / 100);
        ((at as i32 + steps) as usize, (d - steps * 100) as i8)
    };
    let from = selected / cols;
    let (to, mut y) = axis(offset.1 as i32 + dy, from, (n - 1) / cols);
    let base = if to == from { selected } else { row_in_grid(n, selected, to as i32 - from as i32, cols) };
    let first = to * cols;
    let (column, mut x) = axis((offset.0 as i32 + dx) * dir, base - first, (n - first).min(cols) - 1);
    x *= dir as i8;
    // Ignore small perpendicular drift during a straight swipe. At a
    // blocked edge the free axis must still respond to a diagonal push.
    let drift = |prev: i8, next: i8, minor: i32, major: i32| prev.abs() <= REST && next.abs() < 30 && minor.abs() * 5 <= major.abs() * 2;
    if to == from && (first + column != base || x != offset.0) && drift(offset.1, y, dy, dx) {
        y = 0;
    } else if first + column == base && (to != from || y != offset.1) && drift(offset.0, x, dx, dy) {
        x = 0;
    }
    *offset = (x, y);
    first + column
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    let n = st.switch.len();
    let filter = if st.draft(Field::Filter).is_empty() { 0.0 } else { 40.0 };
    if n == 0 {
        return (380.0, 130.0 + filter);
    }
    let (cols, w, h) = grid(n, ctx);
    ((cols as f32 * w + 2.0 * PAD).max(260.0), n.div_ceil(cols) as f32 * h + 2.0 * PAD + filter)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area().inset(PAD, PAD);
    if !st.draft(Field::Filter).is_empty() {
        let mut f = a.cut_top(34.0);
        a.cut_top(6.0);
        ui.p.icon(g::SEARCH, f.cut_left(28.0), 14.0, c.dim);
        ui.edit(f, Field::Filter, "", 14.0);
    }
    if st.switch.is_empty() {
        return ui.empty(a, g::WINDOW, tr("No windows"), if st.draft(Field::Filter).is_empty() { "" } else { tr("Nothing matches") });
    }
    let (cols, w, h) = grid(st.switch.len(), ui.ctx);
    let left = a.cx() - cols as f32 * w / 2.0;
    let mut close = None;
    for (i, hwnd) in st.switch.iter().enumerate() {
        let Some(win) = st.wins.iter().find(|x| x.hwnd == *hwnd) else { continue };
        let id = st.owner.get(hwnd).cloned().unwrap_or_default();
        let (x, y) = cell(i, st.switch.len(), cols);
        let r = rect(left + x * w, a.y + y * h, w, h).inset(GAP * 0.5, GAP * 0.5);
        let on = i == st.selected;
        // Keep the active title and badge unambiguous even during a swipe.
        if on {
            let tint = if st.swipe_offset.is_some() {
                0.12
            } else if c.dark {
                0.22
            } else {
                0.14
            };
            ui.chosen(r, 16.0, tint);
            if c.edge.is_none() && st.swipe_offset.is_none() {
                ui.p.stroke(r.inset(1.25, 1.25), 14.75, 2.5, c.accent);
            }
        } else {
            ui.plate(r, 16.0, c.card);
        }
        let s = ui.spot(r, &win.title, 16.0, Act::Window(*hwnd));
        s.role = Role::Radio(on);
        // Where pointing does not choose, it still has to show what a click would hit.
        s.glow = st.cfg.switcher.by_click.then_some(16.0);
        let mut t = rect(r.x + 10.0, r.y + 5.0, r.w - 14.0, 22.0);
        ui.picture(&IconRef::App(id.clone()), t.cut_left(18.0).center(17.0, 17.0));
        t.cut_left(7.0);
        if st.pointed == Some(*hwnd) {
            close = Some((t.cut_right(24.0).center(24.0, 24.0), format!("{} {}", tr("Close"), win.title), *hwnd));
        } else if i < 9 {
            let badge = t.cut_right(24.0).center(19.0, 19.0);
            if on {
                ui.p.fill(badge, 9.5, c.accent);
            }
            ui.center(&(i + 1).to_string(), badge, 11.0, 600, if on { c.on_accent } else { c.dim });
        }
        ui.text(&win.title, t, 12.0, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
        let shot = rect(r.x + 7.0, r.y + 30.0, r.w - 14.0, r.h - 37.0);
        ui.plate(shot, 11.0, c.card);
        if win.minimized {
            // The window manager keeps the last picture of it, which covers this. One that was never open has none.
            ui.picture(&IconRef::App(id), shot.center(48.0, 48.0));
        }
        ui.out.thumbs.push((*hwnd, shot));
    }
    // Behind all the others, which keep their numbers while the pointer goes from one to the next.
    if let Some((r, label, hwnd)) = close {
        ui.icon_button(r, g::CLOSE, &label, Act::CloseWindow(hwnd));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Draw the windows given as (window, app, minimized), and say which have a live picture.
    fn drawn(st: &mut State, windows: &[(isize, &str, bool)]) -> Vec<isize> {
        out(st, windows).thumbs.iter().map(|t| t.0).collect()
    }
    fn out(st: &mut State, windows: &[(isize, &str, bool)]) -> Out {
        use windows::Win32::System::WinRT::*;
        // The compositor wants one on its thread.
        let queue = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(queue) }.unwrap();
        for &(hwnd, id, minimized) in windows {
            st.wins.push(smooth_platform::wins::Win { hwnd, title: "Files".into(), aumid: id.into(), exe: String::new(), pid: 1, minimized, monitor: 0 });
            st.owner.insert(hwnd, id.into());
            st.switch.push(hwnd);
        }
        let st = &*st;
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920.0, h: 1080.0 };
        let (w, h) = size(st, ctx);
        let mut out = Out::default();
        let gfx = smooth_compose::Gfx::new().unwrap();
        gfx.offscreen(w.ceil() as u32, h.ceil() as u32, 1.0, |p| {
            p.inner(rect(0.0, 0.0, w, h), |p| {
                let mut ui = Ui::new(p, st, ctx);
                draw(&mut ui);
                out = ui.done();
            })
        })
        .unwrap();
        out
    }
    fn state() -> State {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None };
        State::new(Default::default(), look)
    }
    #[test]
    fn swipe_outline_follows_in_both_axes_and_stays_in_the_panel() {
        let panel = rect(100., 50., 1030., 760.);
        let card = rect(454., 313., 322., 230.);
        assert_eq!(follow(card, panel, (0, 0)), card);
        let mut last = card;
        for i in 7..=49 {
            let r = follow(card, panel, (i, -i));
            assert!(r.x > last.x && r.y < last.y && r.contains(card.cx(), card.cy()));
            last = r;
        }
        let edge = rect(120., 70., card.w, card.h);
        let r = follow(edge, panel, (-70, -70));
        assert_eq!(r, edge);
    }
    #[test]
    fn crossing_a_card_in_either_direction_never_jumps_or_wraps() {
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920., h: 1080. };
        let panel = rect(0., 0., 692., 270.);
        let first = rect(20., 20., 322., 230.);
        let mut at = 0;
        let mut offset = (0, 0);
        let mut x = first.x;
        for dx in [1, -1] {
            for _ in 0..100 {
                at = drag(2, at, ctx, false, &mut offset, (dx, 0));
                let card = first.offset(at as f32 * 330., 0.);
                let next = follow(card, panel, offset).x;
                assert!((0.0..=6.0).contains(&((next - x) * dx as f32)));
                x = next;
            }
            assert_eq!(offset, (0, 0));
            assert_eq!(x, if dx > 0 { 350. } else { 20. });
        }
    }
    #[test]
    fn drag_stops_at_every_corner_and_reverses_without_stored_travel() {
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920., h: 1080. };
        let n = 9;
        let cols = grid(n, ctx).0;
        let bottom = (n - 1) / cols * cols;
        assert!(bottom > 0 && bottom + cols > n);
        for rtl in [false, true] {
            let dir = if rtl { -1 } else { 1 };
            for (x, y, corner) in [(-1, -1, 0), (1, -1, cols - 1), (-1, 1, bottom), (1, 1, n - 1)] {
                let mut offset = (0, 0);
                let mut at = 2;
                for d in [1200, 8, 61, 76, 150, 2000] {
                    at = drag(n, at, ctx, rtl, &mut offset, (x * dir * d, y * d));
                    assert_eq!((at, offset), (corner, (0, 0)));
                }
                assert_eq!(drag(n, at, ctx, rtl, &mut offset, (-x * dir * 40, y * 200)), corner);
                assert_eq!(offset, ((-x * dir * 40) as i8, 0));
                assert_eq!(drag(n, at, ctx, rtl, &mut offset, (-x * dir * 31, 0)), (corner as i32 - x) as usize);
            }
        }
    }
    #[test]
    fn gradual_cross_axis_drift_does_not_change_rows() {
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920., h: 1080. };
        let mut offset = (0, 0);
        let mut at = 0;
        for (i, dx) in [74, 102, 100, 100].into_iter().enumerate() {
            at = drag(9, at, ctx, false, &mut offset, (dx, 25));
            assert_eq!((at, offset.1), (i + 1, 0));
        }
        assert_eq!(drag(9, at, ctx, false, &mut offset, (100, 75)), 8);
    }
    #[test]
    fn selection_is_local_to_one_card() {
        let mut st = state();
        st.selected = 1;
        let frame = out(&mut st, &[(1, "", false), (2, "", false)]);
        assert!(frame.ring.is_none());
        assert!(matches!(frame.spots[0].role, Role::Radio(false)));
        assert!(matches!(frame.spots[1].role, Role::Radio(true)));
        let (card, shot) = (frame.spots[1].r, frame.thumbs[1].1);
        assert!(shot.x > card.x + 3.0 && shot.right() < card.right() - 3.0 && shot.bottom() < card.bottom() - 3.0);
    }
    #[test]
    fn minimized_windows_have_a_picture_too() {
        assert_eq!(drawn(&mut state(), &[(1, "", false), (2, "", true)]), [1, 2]);
    }
    #[test]
    fn the_window_under_the_pointer_can_be_closed() {
        let mut st = state();
        st.pointed = Some(1);
        let is = out(&mut st, &[(1, "", false), (2, "", false)]).spots.into_iter().map(|s| s.act).collect::<Vec<_>>();
        assert!(matches!(is[..], [Act::Window(1), Act::Window(2), Act::CloseWindow(1)]), "the windows keep their places");
    }
    #[test]
    fn a_chosen_icon_is_shown_here_too() {
        let mut st = state();
        st.cfg.bar.icons.insert("a".into(), r"C:\a.png".into());
        drawn(&mut st, &[(1, "a", false), (2, "b", false)]);
        let mut asked: Vec<String> = st.wanted.borrow_mut().drain().collect();
        asked.sort();
        assert_eq!(asked, [r"C:\a.png", "a", "b"], "its own one as well, until the chosen one is there");
    }

    #[test]
    fn any_number_of_windows_fits_the_screen() {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (1080.0, 1920.0), (2560.0, 1440.0)] {
            let ctx = Ctx { apps: 0, monitor: 0, w, h };
            for n in 1..60 {
                let (cols, tw, th) = grid(n, ctx);
                assert!(cols as f32 * tw + 2.0 * PAD <= w && n.div_ceil(cols) as f32 * th + 2.0 * PAD <= h * 0.8, "{n} on {w}x{h}");
                assert!(tw > 40.0, "{n} on {w}x{h}: {tw}");
            }
        }
    }

    #[test]
    fn moving_vertically_reaches_the_nearest_card_before_first_paint() {
        let ctx = Ctx { apps: 0, monitor: 0, w: 1920., h: 1080. };
        assert_eq!(row(5, 2, 1, ctx), 4);
        assert_eq!(row(5, 0, 1, ctx), 3);
        assert_eq!(row(5, 3, -1, ctx), 0);
        assert_eq!(row(5, 4, 2, ctx), 4);
        assert_eq!(row(12, 1, 2, ctx), 9);
        assert_eq!(row(12, 9, -2, ctx), 1);
    }
    #[test]
    fn a_short_last_row_stands_in_the_middle() {
        let cells = |n, cols| (0..n).map(|i| cell(i, n, cols)).collect::<Vec<_>>();
        assert_eq!(cells(5, 3), [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (0.5, 1.0), (1.5, 1.0)]);
        assert_eq!(cells(4, 2), [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]);
        assert_eq!(cells(1, 1), [(0.0, 0.0)]);
    }

    #[test]
    fn nine_windows_use_two_centered_rows_on_landscape_screens() {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (2560.0, 1440.0), (3840.0, 2160.0)] {
            let ctx = Ctx { apps: 0, monitor: 0, w, h };
            assert_eq!(grid(8, ctx).0, 4);
            let (cols, tw, th) = grid(9, ctx);
            assert_eq!(cols, 5);
            assert_eq!(cell(5, 9, cols), (0.5, 1.0));
            assert_eq!(cell(8, 9, cols), (3.5, 1.0));
            assert!(cols as f32 * tw + 2.0 * PAD <= w * 0.86 + 0.01);
            assert!(2.0 * th + 2.0 * PAD <= h * 0.74 + 0.01);
            assert_eq!(grid(10, ctx).0, 5);
        }
    }

    #[test]
    fn wide_rather_than_tall() {
        let ctx = Ctx { apps: 10, monitor: 1, w: 1920.0, h: 1080.0 };
        let cols = |n| grid(n, ctx).0;
        assert_eq!((cols(1), cols(2), cols(3), cols(4)), (1, 2, 3, 2));
        assert_eq!((cols(5), cols(6), cols(7), cols(8), cols(9)), (3, 3, 4, 4, 5));
    }
}
