//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::applist::{self, AppsLayout, LETTERS};
use smooth_core::i18n::tr;
use smooth_core::phone::{ActionKind, PhoneState};
use smooth_core::{rect, Rect};

const PAD: f32 = 18.0;
const MAIN_W: f32 = 640.0;
const SIDE_W: f32 = 276.0;
const SIDE_GAP: f32 = 16.0;
const COLS: usize = 6;
const TILE: f32 = 80.0;
const RECENT_APPS: usize = 12;
const RECENT_ROW: f32 = 44.0;
const RECENT_CLOSED: usize = 4;
const RECENT_OPEN: usize = 10;
const JUMP_H: f32 = 28.0;
const LETTER_H: f32 = 26.0;
const APP_ROW: f32 = 42.0;
const LIST_COLS: usize = 2;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;

/// Recently used installed apps shown at the top of Start.
fn recent_apps(st: &State) -> Vec<&str> {
    if !st.cfg.search.recent_apps {
        return vec![];
    }
    st.recent_apps.shown(|id| st.app(id).is_some()).into_iter().take(RECENT_APPS).collect()
}
/// The apps listed below the recent sections.
fn listed(st: &State) -> &[smooth_platform::apps::App] {
    if st.cfg.search.all_apps {
        &st.apps
    } else {
        &[]
    }
}
fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}
fn show_phone(st: &State, ctx: Ctx) -> bool {
    st.cfg.search.phone_link && !searching(st) && st.phone.is_some() && ctx.w >= MAIN_W + SIDE_GAP + SIDE_W + 40.0
}
fn recent(st: &State) -> usize {
    if !st.cfg.search.recent {
        return 0;
    }
    let cap = if st.recent_more { RECENT_OPEN } else { RECENT_CLOSED };
    st.recent.len().min(cap)
}
fn recent_apps_height(st: &State) -> f32 {
    if !st.cfg.search.recent_apps {
        return 0.0;
    }
    30.0 + recent_apps(st).len().div_ceil(COLS).max(1) as f32 * TILE
}
fn recent_height(st: &State) -> f32 {
    let n = recent(st);
    if n == 0 {
        0.0
    } else {
        30.0 + n.div_ceil(2) as f32 * RECENT_ROW
    }
}
fn apps_start_y(st: &State) -> f32 {
    recent_apps_height(st) + recent_height(st)
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    let rec_apps = if st.cfg.search.recent_apps { 30.0 + recent_apps(st).len().div_ceil(COLS).clamp(1, 2) as f32 * TILE } else { 0.0 };
    let rec = if st.cfg.search.recent { st.recent.len().min(RECENT_CLOSED).div_ceil(2) as f32 } else { 0.0 };
    let apps = if listed(st).is_empty() {
        0.0
    } else if st.cfg.search.all_apps_layout == AppsLayout::List {
        34.0 + JUMP_H + LETTER_H + 4.0 * APP_ROW
    } else {
        34.0 + 2.4 * TILE
    };
    let list = rec_apps + if rec > 0.0 { 30.0 + rec * RECENT_ROW } else { 0.0 } + apps;
    let w = if show_phone(st, ctx) { MAIN_W + SIDE_GAP + SIDE_W } else { MAIN_W };
    let min_h = if show_phone(st, ctx) { 524.0 } else { 0.0 };
    (w, (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).max(min_h).min(ctx.h - 24.0))
}

pub fn draw(ui: &mut Ui) {
    let (st, c, ctx) = (ui.st, ui.c, ui.ctx);
    let mut area = ui.p.area().inset(PAD, PAD);
    if show_phone(st, ctx) {
        let side = area.cut_right(SIDE_W);
        let gap = area.cut_right(SIDE_GAP);
        ui.p.fill(rect(gap.cx() - 0.5, area.y + 4.0, 1.0, area.h - 8.0), 0.5, c.line);
        if let Some(phone) = &st.phone {
            draw_phone(ui, side, phone);
        }
    }
    let mut a = area;
    let top = a.cut_top(48.0);
    ui.field(top, Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    let apps = listed(st);
    let apps_h = if apps.is_empty() {
        0.0
    } else if st.cfg.search.all_apps_layout == AppsLayout::List {
        let names: Vec<&str> = apps.iter().map(|x| x.name.as_str()).collect();
        let groups = applist::group_indices(&names);
        let body_h: f32 = groups.iter().map(|(_, items)| LETTER_H + items.len().div_ceil(LIST_COLS) as f32 * APP_ROW).sum();
        34.0 + JUMP_H + body_h
    } else {
        34.0 + apps.len().div_ceil(COLS) as f32 * TILE
    };
    let list = apps_start_y(st) + apps_h;
    ui.out.body = Some((a, list));

    let me = foot.cut_left(260.0);
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    ui.p.fill(pic, 15.0, c.accent);
    let name = if st.user.is_empty() { &st.cfg.general.name } else { &st.user };
    let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
    ui.center(&initial, pic, 13.5, 600, c.on_accent);
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
    ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in [
        // Behind a menu, so that no single click turns the computer off.
        (g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))),
        (g::LOCK, tr("Lock"), Act::Session(Session::Lock)),
        (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
    ] {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
    if st.cfg.search.phone_link && st.phone_installed && !show_phone(st, ctx) {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), g::PHONE, tr("Phone Link"), Act::Url("ms-phone:".into())).tip = Some(tr("Phone Link").into());
    }
}

fn tile_menu(ui: &mut Ui, r: Rect, id: &str, menu: Menu) {
    let name = ui.st.app_name(id);
    let q = r.inset(4.0, 3.0);
    ui.spot(q, &name, 14.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(menu));
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), rect(q.cx() - 18.0, q.y + 9.0, 36.0, 36.0));
    ui.center(&name, rect(q.x + 5.0, q.bottom() - 24.0, q.w - 10.0, 18.0), 11.5, 400, ui.c.text);
}

fn tile(ui: &mut Ui, r: Rect, id: &str) {
    tile_menu(ui, r, id, Menu::StartApp(id.into()));
}

fn list_row(ui: &mut Ui, r: Rect, id: &str) {
    let name = ui.st.app_name(id);
    let mut q = r.inset(2.0, 2.0);
    ui.spot(q, &name, 10.0, Act::Launch(id.into())).alt = Act::Open(What::Menu(Menu::StartApp(id.into())));
    q.cut_left(8.0);
    let key = ui.st.cfg.bar.icons.get(id).map_or(id, |s| s.as_str());
    ui.picture(&IconRef::App(key.into()), q.cut_left(28.0).center(26.0, 26.0));
    q.cut_left(10.0);
    ui.text(&name, q, 13.0, 400, ui.c.text);
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if st.cfg.search.recent_apps {
        ui.text(tr("Recent apps"), a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        let rec_apps = recent_apps(st);
        if rec_apps.is_empty() {
            ui.text(tr("Apps you open appear here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
        }
        for row in rec_apps.chunks(COLS) {
            for (id, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                tile_menu(ui, r, id, Menu::RecentApp((*id).into()));
            }
        }
    }
    let rec_n = recent(st);
    if rec_n > 0 {
        let mut head = a.cut_top(30.0);
        if st.recent.len() > RECENT_CLOSED {
            let label = if st.recent_more { tr("Less") } else { tr("More") };
            let w = ui.p.measure(label, 12.0, 600) + 18.0;
            let b = head.cut_right(w).center(w, 24.0);
            ui.spot(b, label, 8.0, Act::RecentMore);
            ui.center(label, b, 12.0, 600, c.dim);
        }
        ui.text(tr("Recent files"), head.inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.recent[..rec_n].chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(RECENT_ROW).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 10.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(26.0).center(24.0, 24.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    let apps = listed(st);
    if apps.is_empty() {
        return;
    }
    let mut head = a.cut_top(34.0);
    for (layout, gl, label) in [(AppsLayout::Grid, g::GRID, tr("Grid")), (AppsLayout::List, g::LIST, tr("List"))] {
        let b = head.cut_right(30.0).center(26.0, 26.0);
        if st.cfg.search.all_apps_layout == layout {
            ui.p.fill(b, 8.0, c.track);
        }
        ui.spot(b, label, 8.0, Act::StartLayout(layout)).tip = Some(label.into());
        ui.p.icon(gl, b, 13.0, if st.cfg.search.all_apps_layout == layout { c.text } else { c.faint });
    }
    ui.text(tr("All apps"), head.inset(6.0, 0.0), 13.0, 600, c.dim);

    if st.cfg.search.all_apps_layout == AppsLayout::Grid {
        for row in apps.chunks(COLS) {
            for (app, r) in row.iter().zip(a.cut_top(TILE).columns(COLS, 0.0)) {
                tile(ui, r, &app.id);
            }
        }
        return;
    }

    let names: Vec<&str> = apps.iter().map(|x| x.name.as_str()).collect();
    let groups = applist::group_indices(&names);
    let base_y = apps_start_y(st) + 34.0 + JUMP_H;
    let offsets = applist::section_offsets(&groups, LETTER_H, APP_ROW, LIST_COLS);

    // 1-click `# A–Z` jump bar.
    let strip = a.cut_top(JUMP_H).inset(2.0, 2.0);
    for (ch, cell) in LETTERS.into_iter().zip(strip.columns(LETTERS.len(), 0.0)) {
        let label = ch.to_string();
        if let Some((_, off)) = offsets.iter().find(|(k, _)| *k == ch) {
            let y = (base_y + off - 12.0).max(0.0).round() as i32;
            ui.spot(cell, &label, 6.0, Act::ScrollTo(y));
            ui.center(&label, cell, 11.0, 600, c.dim);
        } else {
            ui.center(&label, cell, 11.0, 400, c.faint.alpha(0.35));
        }
    }

    for (ch, items) in &groups {
        let h = a.cut_top(LETTER_H);
        let label = ch.to_string();
        ui.text(&label, h.inset(8.0, 2.0), 12.0, 600, c.accent);
        for pair in items.chunks(LIST_COLS) {
            for (&idx, r) in pair.iter().zip(a.cut_top(APP_ROW).columns(LIST_COLS, 6.0)) {
                list_row(ui, r, &apps[idx].id);
            }
        }
    }
}

fn action_glyph(kind: ActionKind) -> char {
    match kind {
        ActionKind::Messages => g::CHAT,
        ActionKind::Calls => g::CALL,
        ActionKind::Photos => g::PICTURE,
        ActionKind::Files => g::SEND,
        ActionKind::Notifications => g::BELL,
        ActionKind::Settings => g::SETTINGS,
        _ => g::PHONE,
    }
}

fn action_label(kind: ActionKind, fallback: &str) -> &str {
    match kind {
        ActionKind::Messages => tr("Messages"),
        ActionKind::Calls => tr("Calls"),
        ActionKind::Photos => tr("Photos"),
        ActionKind::Files => tr("Send files"),
        _ => fallback,
    }
}

fn draw_phone(ui: &mut Ui, mut a: Rect, phone: &PhoneState) {
    use smooth_core::color::Color;
    let (st, c) = (ui.st, ui.c);
    let tint = st.phone_wall.as_ref().and_then(|(_, t)| *t).unwrap_or(c.accent);

    // Continuity hero card: live miniature phone with real wallpaper + circular battery ring.
    let hero = a.cut_top(118.0);
    ui.p.fill_gradient(hero, 18.0, &[(0.0, tint.alpha(if c.dark { 0.22 } else { 0.14 })), (1.0, c.card)], true);
    ui.p.stroke(hero, 18.0, 0.75, tint.mix(c.rim, 0.55).alpha(if c.dark { 0.24 } else { 0.45 }));
    let mut hi = hero.inset(12.0, 12.0);
    let phone_r = hi.cut_left(54.0);
    // Hardware bezel.
    ui.p.fill(phone_r, 12.5, smooth_core::color::rgb(0x0b0b0f));
    ui.p.stroke(phone_r, 12.5, 1.2, if c.dark { Color::WHITE.alpha(0.28) } else { Color::BLACK.alpha(0.22) });
    let screen = phone_r.inset(2.5, 2.5);
    match &st.phone_wall {
        Some((bmp, _)) => ui.p.image(bmp, screen, 10.0, 1.0),
        None => ui.p.fill_gradient(screen, 10.0, &[(0.0, tint.mix(smooth_core::color::rgb(0x1f2430), 0.55)), (1.0, smooth_core::color::rgb(0x101319))], false),
    }
    // Top scrim keeps the miniature clock readable over any wallpaper.
    ui.p.fill_gradient(rect(screen.x, screen.y, screen.w, 34.0), 10.0, &[(0.0, Color::BLACK.alpha(0.42)), (1.0, Color::BLACK.alpha(0.0))], false);
    // Dynamic Island capsule + lock-screen clock + home indicator.
    ui.p.fill(rect(screen.cx() - 7.5, screen.y + 4.0, 15.0, 3.6), 1.8, Color::BLACK.alpha(0.85));
    let clock = st.clock(smooth_core::date::minutes(st.now));
    ui.center(&clock, rect(screen.x + 2.0, screen.y + 12.5, screen.w - 4.0, 14.0), 10.0, 600, Color::WHITE.alpha(0.95));
    ui.p.fill(rect(screen.cx() - 8.5, screen.bottom() - 5.2, 17.0, 2.0), 1.0, Color::WHITE.alpha(0.72));
    ui.p.stroke(screen, 10.0, 0.5, Color::WHITE.alpha(0.14));
    ui.spot(phone_r, tr("Open Phone Link"), 12.5, Act::Url("ms-phone:".into())).tip = Some(tr("Open Phone Link").into());

    hi.cut_left(14.0);
    let mut top = hi.cut_top(24.0);
    let open = top.cut_right(26.0).center(24.0, 24.0);
    ui.icon_button(open, g::WINDOW, tr("Open Phone Link"), Act::Url("ms-phone:".into())).tip = Some(tr("Open Phone Link").into());
    ui.text(&phone.name, top, 14.5, 600, c.text);

    let mut status_row = hi.cut_top(18.0);
    let dot = rect(status_row.x, status_row.cy() - 3.0, 6.0, 6.0);
    ui.p.fill(dot, 3.0, if phone.connected { c.good } else { c.faint });
    status_row.cut_left(11.0);
    ui.text(if phone.connected { tr("Connected") } else { tr("Not connected") }, status_row, 11.5, 400, c.dim);

    if let Some(pct) = phone.battery {
        let mut bat = hi.cut_bottom(40.0);
        let ring = bat.cut_left(36.0);
        let col = if pct < 15 && !phone.charging {
            c.bad
        } else if pct <= 25 && !phone.charging {
            c.warn
        } else {
            c.good
        };
        ui.p.ring(ring.cx(), ring.cy(), 13.5, 3.2, pct as f32 / 100.0, col, c.track);
        ui.p.icon(if phone.charging { g::BOLT } else { g::PHONE }, ring, 10.5, if phone.charging { col } else { c.dim });
        bat.cut_left(10.0);
        let pct_txt = format!("{pct}%");
        if phone.charging {
            ui.text(&pct_txt, rect(bat.x, bat.y + 3.0, bat.w, 19.0), 16.0, 600, c.text);
            ui.text(tr("Charging"), rect(bat.x, bat.y + 21.0, bat.w, 15.0), 11.0, 400, col);
        } else {
            ui.text(&pct_txt, bat, 17.0, 600, c.text);
        }
    }

    a.cut_top(12.0);
    // 2×2 Quick Actions with soft circular icon badges.
    for row in phone.actions.chunks(2) {
        let line = a.cut_top(62.0);
        for (act, r) in row.iter().zip(line.columns(2, 8.0)) {
            let q = r.inset(0.0, 1.0);
            ui.p.fill(q, 14.0, c.card);
            ui.p.stroke(q, 14.0, 0.75, c.rim.alpha(if c.dark { 0.09 } else { 0.55 }));
            let label = action_label(act.kind, &act.label);
            ui.spot(q, label, 14.0, Act::Url(act.url.clone()));
            let badge = rect(q.cx() - 14.0, q.y + 8.5, 28.0, 28.0);
            ui.p.fill(badge, 14.0, c.accent.alpha(if c.dark { 0.16 } else { 0.12 }));
            ui.p.icon(action_glyph(act.kind), badge, 14.0, c.accent);
            ui.center(label, rect(q.x + 6.0, q.bottom() - 21.5, q.w - 12.0, 17.0), 11.5, 600, c.text);
        }
        a.cut_top(8.0);
    }

    // Bottom footer inside companion sidebar.
    let mut foot = a.cut_bottom(34.0);
    let gear = foot.cut_right(34.0).center(30.0, 30.0);
    ui.icon_button(gear, g::SETTINGS, tr("Settings"), Act::Url("ms-phone:settings".into())).tip = Some(tr("Settings").into());
    ui.button(foot, Some(g::PHONE), tr("Open Phone Link"), Kind::Quiet, Act::Url("ms-phone:".into()));

    // Grouped Notification Center-style recent phone activity card.
    if !phone.recent.is_empty() && a.h >= 74.0 {
        a.cut_top(4.0);
        ui.text(tr("Recent"), a.cut_top(24.0).inset(4.0, 0.0), 12.0, 600, c.dim);
        let row_h = 48.0;
        let max_rows = ((a.h - 6.0) / row_h).floor().max(0.0) as usize;
        let shown = phone.recent.len().min(max_rows);
        if shown > 0 {
            let group = a.cut_top(shown as f32 * row_h);
            ui.p.fill(group, 14.0, c.card);
            ui.p.stroke(group, 14.0, 0.75, c.rim.alpha(if c.dark { 0.08 } else { 0.5 }));
            let mut g_area = group;
            for (i, item) in phone.recent[..shown].iter().enumerate() {
                let row = g_area.cut_top(row_h);
                if i > 0 {
                    ui.p.fill(rect(row.x + 48.0, row.y, row.w - 58.0, 1.0), 0.0, c.line);
                }
                let mut r = row.inset(8.0, 2.0);
                ui.spot(row, &item.title, if i == 0 || i + 1 == shown { 12.0 } else { 6.0 }, Act::Url(item.url.clone()));
                let icon_r = r.cut_left(28.0).center(28.0, 28.0);
                match st.phone_icons.get(i).and_then(|o| o.as_ref()) {
                    Some(bmp) => ui.p.image(bmp, icon_r, 7.0, 1.0),
                    None => {
                        ui.p.fill(icon_r, 7.0, c.track);
                        ui.p.icon(action_glyph(item.kind), icon_r, 14.0, c.dim);
                    }
                }
                r.cut_left(10.0);
                if item.sub.is_empty() {
                    ui.text(&item.title, r, 12.5, 600, c.text);
                } else {
                    ui.text(&item.title, rect(r.x, r.y + 4.0, r.w, 18.0), 12.5, 600, c.text);
                    ui.text(&item.sub, rect(r.x, r.y + 21.0, r.w, 16.0), 11.0, 400, c.dim);
                }
            }
        }
    }
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut foot = a.cut_bottom(20.0);
    for (key, what) in [("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))] {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.p.fill(k, 6.0, c.track);
        ui.center(key, k, 11.0, 600, c.dim);
        foot.cut_left(7.0);
        let w = ui.p.measure(what, 11.5, 400) + 18.0;
        ui.text(what, foot.cut_left(w), 11.5, 400, c.faint);
    }
    a.cut_bottom(12.0);
    let mut side = a.cut_right(a.w * 0.4);
    a.cut_right(14.0);
    if st.results.is_empty() {
        ui.empty(a, g::SEARCH, tr("Nothing found"), st.draft(Field::Search));
        return;
    }
    for (i, h) in st.results.iter().take(ROWS).enumerate() {
        let r = a.cut_top(ROW);
        let q = r.inset(0.0, 1.5);
        if i == st.selected {
            ui.out.ring = Some((q, 13.0));
        }
        let s = ui.spot(q, &format!("{}. {}", h.title, h.kind), 13.0, Act::Result(i));
        s.role = Role::Radio(i == st.selected);
        s.alt = match (&h.act, &h.icon) {
            (Act::Launch(id), _) => Act::Open(What::Menu(Menu::StartApp(id.clone()))),
            (_, IconRef::File(p)) => Act::Open(What::Menu(Menu::File(p.clone()))),
            _ => Act::None,
        };
        let mut r = q.inset(10.0, 0.0);
        ui.picture(&h.icon, r.cut_left(30.0).center(28.0, 28.0));
        r.cut_left(12.0);
        let w = ui.p.measure(h.kind, 11.5, 400) + 4.0;
        ui.right(h.kind, r.cut_right(w), 11.5, 400, c.faint);
        r.cut_right(8.0);
        if h.sub.is_empty() {
            ui.text(&h.title, r, 13.5, 600, c.text);
        } else {
            ui.text(&h.title, rect(r.x, r.y + 5.0, r.w, 20.0), 13.5, 600, c.text);
            ui.text(&h.sub, rect(r.x, r.y + 24.0, r.w, 17.0), 11.5, 400, c.dim);
        }
    }
    let Some(h) = st.results.get(st.selected) else { return };
    ui.card(side);
    side = side.inset(14.0, 16.0);
    let file = matches!(h.icon, IconRef::File(_));
    let pic = side.cut_top(if file { 76.0 } else { 62.0 });
    match &h.icon {
        IconRef::File(p) => ui.picture(&IconRef::File(format!("preview:{p}")), pic.center(110.0, 72.0)),
        i => ui.picture(i, pic.center(58.0, 58.0)),
    }
    side.cut_top(10.0);
    ui.center(&h.title, side.cut_top(24.0), 16.0, 600, c.text);
    ui.center(if h.sub.is_empty() { h.kind } else { &h.sub }, side.cut_top(20.0), 12.0, 400, c.dim);
    side.cut_top(12.0);
    ui.button(side.cut_top(36.0), None, tr("Open"), Kind::Primary, Act::Result(st.selected));
    for (gl, l, act) in &h.more {
        if side.h < LINE {
            break;
        }
        side.cut_top(2.0);
        let mut r = side.cut_top(32.0);
        let bad = *gl == g::DELETE;
        ui.spot(r, l, 10.0, act.clone());
        r.cut_left(10.0);
        ui.p.icon(*gl, r.cut_left(18.0), 14.0, if bad { c.bad } else { c.dim });
        r.cut_left(10.0);
        ui.text(l, r, 13.0, 400, if bad { c.bad } else { c.text });
    }
}
