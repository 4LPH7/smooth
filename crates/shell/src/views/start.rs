//! Start and search are one panel: typing turns the first into the second.
use crate::state::*;
use crate::ui::*;
use smooth_core::applist::{self, Row};
use smooth_core::color::{rgb, Color};
use smooth_core::config::{AppsAs, StartAt, StartSize};
use smooth_core::i18n::tr;
use smooth_core::start::Tile;
use smooth_core::{rect, Rect};

use smooth_core::phone::{ActionKind, PhoneState};
const SIDE_W: f32 = 276.;
const SIDE_GAP: f32 = 16.;
const RECENT_APPS: usize = 12;
const RECENT_CLOSED: usize = 4;
const JUMP_H: f32 = 28.;
const PAD: f32 = 18.0;
const TILE: f32 = 92.0;
const COLUMN: f32 = 604.0 / 6.0;
pub const ICON_SIZE: f32 = 40.0;
pub const FOLDER_RADIUS: f32 = 11.5;
const HEADER: f32 = 30.0;
const FOLDER_COLS: usize = 4;
pub const ROWS: usize = 7;
const ROW: f32 = 50.0;
/// The card next to the results: its picture, names and button, and a line for everything else that can be done.
const CARD: f32 = 198.0;
const LINE: f32 = 34.0;
/// What stands above the recent files and all apps.
const HEADING: f32 = 34.0;
const FILE: f32 = 48.0;
/// All apps as a list: a letter, and an app or a folder.
const LETTER: f32 = 30.0;
const APP: f32 = 42.0;
const AZ: &str = "A–Z";

/// How many apps are next to each other, how many rows of pins there are before one has to scroll, and how many of all apps.
fn shape(st: &State) -> (usize, usize, f32) {
    match st.cfg.search.start_size {
        StartSize::Small => (5, 2, 1.4),
        StartSize::Normal => (6, 3, 2.4),
        StartSize::Large => (8, 4, 3.4),
    }
}
/// How many pins are next to each other, in Start itself and in a folder.
pub fn cols(st: &State, folder: bool) -> usize {
    if folder {
        FOLDER_COLS
    } else {
        shape(st).0
    }
}
/// The apps listed below the pins.
fn listed(st: &State) -> Vec<&smooth_platform::apps::App> {
    let s = &st.cfg.search;
    st.apps.iter().filter(|a| s.all_apps && !s.hidden.contains(&a.id)).collect()
}
/// The same as a list.
fn rows(st: &State) -> impl Iterator<Item = (Row, Option<Row>)> + use<> {
    let apps: Vec<(&str, &str)> = listed(st).iter().map(|a| (a.name.as_str(), if st.cfg.search.folders { a.folder.as_str() } else { "" })).collect();
    let mut rows = applist::rows(&apps, &st.open_folders).into_iter().peekable();
    std::iter::from_fn(move || {
        let left = rows.next()?;
        let right = match &left {
            Row::App { inside, .. } => rows.next_if(|r| matches!(r, Row::App {inside: other, ..} if inside == other)),
            _ => None,
        };
        Some((left, right))
    })
}
fn row_height(r: &Row) -> f32 {
    if matches!(r, Row::Letter(_)) {
        LETTER
    } else {
        APP
    }
}
/// The letters all apps begin with, and how far down each of them is.
pub fn letters(st: &State) -> Vec<(char, f32)> {
    let mut y = pins_height(st, usize::MAX) + recent_apps_height(st) + files_height(st) + HEADING;
    match st.cfg.search.apps_as {
        AppsAs::Grid => applist::letters(listed(st).iter().map(|a| a.name.as_str())).into_iter().map(|(l, i)| (l, y + (i / cols(st, false)) as f32 * TILE)).collect(),
        AppsAs::List => {
            y += JUMP_H;
            let mut out = vec![];
            for (r, _) in rows(st) {
                if let Row::Letter(l) = r {
                    out.push((l, y));
                }
                y += row_height(&r);
            }
            out
        }
    }
}
fn searching(st: &State) -> bool {
    !st.draft(Field::Search).trim().is_empty()
}

/// Of the pins with their heading, up to that many rows of them.
fn pins_height(st: &State, most: usize) -> f32 {
    if !st.cfg.search.pinned {
        return 0.0;
    }
    let count = st.cfg.bar.start_pins.as_ref().map_or_else(|| st.pins().len(), |p| p.0.len());
    HEADER + count.div_ceil(cols(st, false)).clamp(1, most) as f32 * TILE
}
fn recent_apps(st: &State) -> Vec<&str> {
    if !st.cfg.search.recent_apps {
        return vec![];
    }
    st.recent_apps.shown(|id| st.app(id).is_some()).into_iter().take(RECENT_APPS).collect()
}
fn recent_apps_height(st: &State) -> f32 {
    if !st.cfg.search.recent_apps {
        return 0.0;
    }
    30.0 + recent_apps(st).len().div_ceil(cols(st, false)).max(1) as f32 * TILE
}
fn show_phone(st: &State, ctx: Ctx) -> bool {
    st.phone_slot && !searching(st) && phone_fits(st, ctx)
}

pub fn phone_fits(st: &State, ctx: Ctx) -> bool {
    st.cfg.search.phone_link && ctx.h >= 550. && ctx.w >= 2. * PAD + shape(st).0 as f32 * COLUMN + SIDE_GAP + SIDE_W + 40.0
}
fn files_height(st: &State) -> f32 {
    match recent(st) {
        0 => 0.0,
        n => HEADING + n.div_ceil(2) as f32 * FILE,
    }
}
fn list_height(st: &State) -> f32 {
    let apps = match st.cfg.search.apps_as {
        _ if listed(st).is_empty() => 0.0,
        AppsAs::Grid => HEADING + listed(st).len().div_ceil(cols(st, false)) as f32 * TILE,
        AppsAs::List => HEADING + JUMP_H + rows(st).map(|(r, _)| row_height(&r)).sum::<f32>(),
    };
    pins_height(st, usize::MAX) + recent_apps_height(st) + files_height(st) + apps
}
/// The first rows of pins, the recent files, and enough of all apps to see that there is more below.
pub fn shown_height(st: &State) -> f32 {
    let (_, pins, apps) = shape(st);
    // Reserve the collapsed rows before Windows returns the first list of recent files.
    let files = if st.cfg.search.recent { HEADING + RECENT_CLOSED.div_ceil(2) as f32 * FILE } else { 0.0 };
    pins_height(st, pins) + recent_apps_height(st) + files + if st.cfg.search.all_apps { HEADING + apps * TILE } else { 0.0 }
}

pub fn size(st: &State, ctx: Ctx) -> (f32, f32) {
    if searching(st) {
        let list = (st.results.len().min(ROWS) as f32 * ROW).max(CARD + 3.0 * LINE);
        // Enough for any of them, so that it stays as it is while going through the list.
        let list = st.results.iter().take(ROWS).map(|h| CARD + h.more.len() as f32 * LINE).fold(list, f32::max);
        return (800.0f32.min(ctx.w - 24.0), PAD + 48.0 + 12.0 + list + 12.0 + 20.0 + PAD);
    }
    rest(st, ctx)
}
/// While nothing is looked for.
fn rest(st: &State, ctx: Ctx) -> (f32, f32) {
    let w = 2.0 * PAD + shape(st).0 as f32 * COLUMN;
    // In the middle of the screen it leaves the bar alone.
    let room = ctx.h - if st.cfg.search.start_at == StartAt::Middle { (2.0 * crate::layout::strip(st)).max(120.0) } else { 24.0 };
    let (w, min_h) = if show_phone(st, ctx) { (w + SIDE_GAP + SIDE_W, 524.) } else { (w, 0.) };
    let list = st.start_list_height.unwrap_or_else(|| shown_height(st));
    (w.min(ctx.w - 24.0), (PAD + 48.0 + 12.0 + list + 10.0 + 40.0 + PAD).max(min_h).min(room))
}
/// Where it is in the middle of the screen. The field stays where it is when typing turns Start into search.
pub fn middle(st: &State, ctx: Ctx, s: (f32, f32)) -> Rect {
    let (m, top) = (crate::layout::middle(ctx, s), crate::layout::middle(ctx, rest(st, ctx)).y);
    rect(m.x, top.min(ctx.h - s.1 - 12.0).max(12.0), s.0, s.1)
}

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let ctx = ui.ctx;
    let mut area = ui.p.area().inset(PAD, PAD);
    if show_phone(st, ctx) {
        let side = area.cut_right(SIDE_W);
        let gap = area.cut_right(SIDE_GAP);
        ui.p.fill(rect(gap.cx() - 0.5, area.y + 4.0, 1.0, area.h - 8.0), 0.5, c.line);
        if let Some(phone) = &st.phone {
            draw_phone(ui, side, phone);
        } else {
            ui.button(side.center(180.0, 40.0), Some(g::PHONE), tr("Open Phone Link"), Kind::Quiet, Act::Url("ms-phone:".into()));
        }
    }
    let mut a = area;

    ui.field(a.cut_top(48.0), Field::Search, tr("Search apps, files and the web"), Some(g::SEARCH), 15.0);
    a.cut_top(12.0);
    if searching(st) {
        return results(ui, a);
    }
    let mut foot = a.cut_bottom(40.0);
    a.cut_bottom(10.0);
    ui.out.body = Some((a, list_height(st)));

    // From the right. The first one behind a menu, so that no single click turns the computer off.
    let mut buttons =
        vec![(g::POWER, tr("Power"), Act::Open(What::Menu(Menu::Power))), (g::LOCK, tr("Lock"), Act::Session(Session::Lock)), (g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into()))];
    if st.cfg.search.phone_link && st.phone_installed && !show_phone(st, ctx) {
        buttons.push((g::PHONE, tr("Phone Link"), Act::Url("ms-phone:".into())));
    }
    if st.cfg.search.places {
        // By the names Windows has for them, wherever they are.
        buttons.extend(
            [(g::PICTURE, tr("Pictures"), "shell:My Pictures"), (g::DOWNLOAD, tr("Downloads"), "shell:Downloads"), (g::FILE, tr("Documents"), "shell:Personal")]
                .map(|(gl, l, at)| (gl, l, Act::Url(at.into()))),
        );
    }
    let me = foot.cut_left((foot.w - 40.0 * buttons.len() as f32).min(260.0));
    let pic = rect(me.x, me.cy() - 15.0, 30.0, 30.0);
    let name = Some(st.cfg.general.name.trim()).filter(|n| !n.is_empty()).unwrap_or(&st.user);
    match st.user_picture.as_ref().and_then(|p| st.icon(p)) {
        Some(b) => ui.p.image(&b, pic, 15.0, 1.0),
        None => {
            ui.p.fill(pic, 15.0, c.accent);
            let initial: String = name.chars().next().unwrap_or('S').to_uppercase().collect();
            ui.center(&initial, pic, 13.5, 600, c.on_accent);
        }
    }
    ui.text(name, rect(pic.right() + 10.0, me.y, me.w - 40.0, me.h), 13.0, 600, c.text);
    ui.spot(me.inset(-4.0, 1.0), tr("Account settings"), 16.0, Act::Url("ms-settings:yourinfo".into()));
    for (gl, l, act) in buttons {
        let b = foot.cut_right(40.0);
        ui.icon_button(b.center(36.0, 36.0), gl, l, act).tip = Some(l.into());
    }
}
fn recent(st: &State) -> usize {
    if st.cfg.search.recent {
        st.recent.len().min(if st.recent_more { 10 } else { RECENT_CLOSED })
    } else {
        0
    }
}

fn app_icon(ui: &Ui, r: Rect, id: &str) {
    ui.picture(&IconRef::App(id.into()), r);
}

/// Centre incomplete rows and let a single row use slightly larger icons.
fn miniature(r: Rect, count: usize, i: usize) -> Rect {
    let size = if count <= 2 { 16.0 } else { 14.0 };
    let x = match (count, i) {
        (1, _) | (3, 2) => 0.0,
        (_, 0 | 2) => -8.0,
        _ => 8.0,
    };
    let y = if count <= 2 {
        0.0
    } else if i < 2 {
        -8.0
    } else {
        8.0
    };
    r.center(size, size).offset(x, y)
}

fn folder_icon<'a>(ui: &Ui, r: Rect, apps: impl Iterator<Item = &'a str> + Clone) {
    if !ui.p.sees(r.inset(-4.0, -4.0)) {
        return;
    }
    if ui.c.edge.is_some() {
        ui.plate(r, FOLDER_RADIUS, ui.c.card);
    }
    let (shadow, top, bottom, rim) = if ui.c.edge.is_some() {
        (0.0, Color::WHITE.alpha(0.0), Color::WHITE.alpha(0.0), 0.0)
    } else if ui.c.dark {
        (0.24, Color::WHITE.alpha(0.33), rgb(0xb9c9ec).alpha(0.18), 0.26)
    } else {
        (0.115, Color::WHITE.alpha(0.90), rgb(0xfafcff).alpha(0.46), 0.84)
    };
    for i in (0..5).rev() {
        let spread = i as f32 * 0.42;
        let shade = rgb(0x02091b).alpha(shadow * (5 - i) as f32 / 15.0);
        ui.p.fill(r.inset(-spread, -spread).offset(0.0, 1.35), FOLDER_RADIUS + spread, shade);
    }
    ui.p.fill_gradient(r, FOLDER_RADIUS, &[(0.0, top), (1.0, bottom)], false);
    ui.p.stroke(r, FOLDER_RADIUS, 0.9, Color::WHITE.alpha(rim));
    ui.p.stroke(r.inset(1.0, 1.0), FOLDER_RADIUS - 1.0, 0.5, Color::WHITE.alpha(0.08));
    let preview = apps.take(4);
    let count = preview.clone().count();
    for (i, id) in preview.enumerate() {
        app_icon(ui, miniature(r, count, i), id);
    }
}

pub fn drag_icon(ui: &Ui, tile: &Tile) {
    let r = ui.p.area().center(ICON_SIZE, ICON_SIZE);
    match tile {
        Tile::App(id) => app_icon(ui, r, id),
        Tile::Folder(id) => {
            if let Some(f) = ui.st.cfg.bar.start_pins.as_ref().and_then(|p| p.folder(*id)) {
                folder_icon(ui, r, f.apps.iter().map(String::as_str));
            }
        }
    }
}

pub fn folder_size(st: &State, ctx: Ctx) -> (f32, f32) {
    let count = st.start_folder().map_or(0, |f| f.apps.len());
    let rows = count.div_ceil(FOLDER_COLS).clamp(1, 3);
    let height = 80.0 + TILE * rows as f32;
    (436.0, height.min(size(st, ctx).1 - 32.0))
}

pub fn folder(ui: &mut Ui) {
    let Some(f) = ui.st.start_folder() else { return };
    let mut a = ui.p.area().inset(PAD, PAD);
    let header = a.cut_top(38.0);
    if ui.st.field == Some(Field::FolderName) {
        ui.field(header.inset(24.0, 0.0), Field::FolderName, tr("Folder name"), None, 16.0);
    } else {
        let width = (ui.p.measure(&f.name, 16.0, 600) + 32.0).clamp(72.0, header.w);
        let title = header.center(width, header.h);
        let s = ui.spot(title, &f.name, 12.0, Act::EditFolder(f.id));
        s.tip = Some(tr("Rename").into());
        ui.center(&f.name, title.inset(8.0, 0.0), 16.0, 600, ui.c.text);
    }
    a.cut_top(6.0);
    ui.out.body = Some((a, TILE * f.apps.len().div_ceil(FOLDER_COLS).max(1) as f32));
}

pub fn folder_body(ui: &mut Ui) {
    let Some(f) = ui.st.start_folder() else { return };
    let mut a = ui.p.area();
    grid(ui, &mut a, Some(f.id));
}

/// The icon inside the shortcut's clickable area, also the origin of a folder opening.
pub fn tile_icon(spot: Rect) -> Rect {
    rect(spot.cx() - ICON_SIZE / 2.0, spot.y + 12.0, ICON_SIZE, ICON_SIZE)
}

fn tile_name(ui: &Ui, r: Rect, name: &str) {
    ui.center(name, rect(r.x + 5.0, r.bottom() - 31.0, r.w - 10.0, 20.0), 12.0, 400, ui.c.text);
}

/// Draw both the static tiles and their individual layers during a drag.
pub fn paint_tile(ui: &Ui, r: Rect, tile: &Tile, group: Option<&str>) {
    let q = r.inset(4.0, 3.0);
    let icon = tile_icon(q);
    let pins = ui.st.cfg.bar.start_pins.as_ref();
    match (tile, group) {
        (Tile::App(id), None) => {
            app_icon(ui, icon, id);
            tile_name(ui, r, &ui.st.app_name(id));
        }
        (Tile::App(id), Some(held)) => {
            folder_icon(ui, icon, [id.as_str(), held].into_iter());
            let base = tr("New folder");
            let name = pins.map_or_else(|| base.to_owned(), |p| p.folder_name(base));
            tile_name(ui, r, &name);
        }
        (Tile::Folder(id), _) => {
            let Some(f) = pins.and_then(|p| p.folder(*id)) else { return };
            folder_icon(ui, icon, f.apps.iter().map(String::as_str).chain(group));
            tile_name(ui, r, &f.name);
        }
    }
    if group.is_some() {
        ui.p.stroke(q.inset(1.0, 1.0), 15.0, 2.0, ui.c.accent);
    }
}

fn grid(ui: &mut Ui, a: &mut Rect, folder: Option<u32>) {
    let st = ui.st;
    let cols = cols(st, folder.is_some());
    let drag = st.pin_drag.as_ref().filter(|d| d.folder == folder);
    let tiles = st.start_pins().tiles(folder).unwrap_or_default();
    if tiles.is_empty() && folder.is_none() {
        ui.text(tr("Right-click an app to pin it here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, ui.c.faint);
    }
    for row in tiles.chunks(cols) {
        for (i, r) in a.cut_top(TILE).columns(cols, 0.0).into_iter().enumerate() {
            ui.out.pin_cells.push(r);
            let Some(tile) = row.get(i) else { continue };
            if drag.is_some() {
                continue;
            }
            let q = r.inset(4.0, 3.0);
            let act = Act::StartTile(tile.clone());
            match tile {
                Tile::App(id) => {
                    ui.spot(q, &st.app_name(id), 16.0, act).alt = Act::Open(What::Menu(Menu::StartApp(id.clone())));
                }
                Tile::Folder(id) => {
                    let Some(f) = st.cfg.bar.start_pins.as_ref().and_then(|p| p.folder(*id)) else { continue };
                    let s = ui.spot(q, &f.name, 16.0, act);
                    s.alt = Act::Open(What::Menu(Menu::StartFolder(*id)));
                    s.detail = tr("Folder").into();
                    s.tip = Some(f.name.clone());
                }
            }
            paint_tile(ui, r, tile, None);
        }
    }
    if let Some(d) = drag {
        if let Some(r) = ui.out.pin_cells.get(d.gap).filter(|_| d.target == smooth_core::start::Target::Insert) {
            ui.chosen(r.inset(5.0, 4.0), 16.0, 0.13);
        }
    }
}

pub fn body(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let mut a = ui.p.area();
    if st.cfg.search.pinned {
        ui.text(tr("Pinned"), a.cut_top(HEADER).inset(6.0, 0.0), 13.0, 600, c.dim);
        grid(ui, &mut a, None);
    }
    if st.cfg.search.recent_apps {
        ui.text(tr("Recent apps"), a.cut_top(30.0).inset(6.0, 0.0), 13.0, 600, c.dim);
        let rec_apps = recent_apps(st);
        if rec_apps.is_empty() {
            ui.text(tr("Apps you open appear here"), a.cut_top(TILE).inset(6.0, 0.0), 13.0, 400, c.faint);
        }
        for row in rec_apps.chunks(cols(st, false)) {
            for (id, r) in row.iter().zip(a.cut_top(TILE).columns(cols(st, false), 0.0)) {
                let q = r.inset(4., 3.);
                ui.spot(q, &st.app_name(id), 14., Act::Launch((*id).into())).alt = Act::Open(What::Menu(Menu::RecentApp((*id).into())));
                app_icon(ui, tile_icon(q), id);
                tile_name(ui, r, &st.app_name(id));
            }
        }
    }
    let rec_n = recent(st);
    if rec_n > 0 {
        let mut head = a.cut_top(HEADING);
        if st.recent.len() > RECENT_CLOSED {
            let label = if st.recent_more { tr("Less") } else { tr("More") };
            let w = ui.p.measure(label, 12.0, 600) + 18.0;
            let b = head.cut_right(w).center(w, 24.0);
            ui.spot(b, label, 8.0, Act::RecentMore);
            ui.center(label, b, 12.0, 600, c.dim);
        }
        ui.text(tr("Recent files"), head.inset(6.0, 0.0), 13.0, 600, c.dim);
        for row in st.recent[..recent(st)].chunks(2) {
            for ((name, path), mut r) in row.iter().zip(a.cut_top(FILE).columns(2, 6.0)) {
                r = r.inset(2.0, 2.0);
                ui.spot(r, name, 12.0, Act::Url(path.clone())).alt = Act::Open(What::Menu(Menu::File(path.clone())));
                r.cut_left(8.0);
                ui.picture(&IconRef::File(path.clone()), r.cut_left(28.0).center(26.0, 26.0));
                r.cut_left(10.0);
                ui.text(name, r, 12.5, 400, c.text);
            }
        }
    }
    // The list takes a moment after the start.
    if listed(st).is_empty() {
        return;
    }
    let mut top = a.cut_top(HEADING).inset(6.0, 0.0);
    for (layout, gl, label) in [(AppsAs::Grid, g::GRID, tr("Grid")), (AppsAs::List, g::LIST, tr("List"))] {
        let b = top.cut_right(30.0).center(26.0, 26.0);
        if st.cfg.search.apps_as == layout {
            ui.p.fill(b, 8.0, c.track);
        }
        ui.spot(b, label, 8.0, Act::StartLayout(layout)).tip = Some(label.into());
        ui.p.icon(gl, b, 13.0, if st.cfg.search.apps_as == layout { c.text } else { c.faint });
    }

    let w = ui.p.measure(AZ, 12.0, 600) + 20.0;
    let az = top.cut_right(w).center(w, 24.0);
    ui.spot(az, tr("Go to a letter"), 9.0, Act::Open(What::Menu(Menu::Letters))).tip = Some(tr("Go to a letter").into());
    ui.center(AZ, az, 12.0, 600, c.dim);
    ui.text(tr("All apps"), top, 13.0, 600, c.dim);
    if st.cfg.search.apps_as == AppsAs::List {
        let available = letters(st);
        let strip = a.cut_top(JUMP_H).inset(2., 2.);
        for (ch, cell) in "#ABCDEFGHIJKLMNOPQRSTUVWXYZ".chars().zip(strip.columns(27, 0.)) {
            let label = ch.to_string();
            if let Some((_, off)) = available.iter().find(|v| v.0 == ch) {
                ui.spot(cell, &label, 6., Act::ScrollTo(off.round() as i32));
                ui.center(&label, cell, 11., 600, c.dim);
            } else {
                ui.center(&label, cell, 11., 400, c.faint);
            }
        }
        return list(ui, a);
    }
    let cols = cols(st, false);
    for row in listed(st).chunks(cols) {
        for (app, r) in row.iter().zip(a.cut_top(TILE).columns(cols, 0.0)) {
            let q = r.inset(4.0, 3.0);
            ui.spot(q, &app.name, 16.0, Act::Launch(app.id.clone())).alt = Act::Open(What::Menu(Menu::StartApp(app.id.clone())));
            app_icon(ui, tile_icon(q), &app.id);
            tile_name(ui, r, &app.name);
        }
    }
}

fn list(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let all = listed(st);
    for (left, right) in rows(st) {
        let line = a.cut_top(row_height(&left));
        let cols = if matches!(left, Row::App { .. }) { 2 } else { 1 };
        for (row, r) in std::iter::once(left).chain(right).zip(line.columns(cols, 6.)) {
            let r = r.inset(2.0, 1.0);
            let (pic, text) = (rect(r.x + 10.0, r.cy() - 13.0, 26.0, 26.0), rect(r.x + 48.0, r.y, r.w - 60.0, r.h));
            match row {
                Row::Letter(l) => {
                    ui.spot(rect(r.x + 6.0, r.y, 36.0, r.h), &l.to_string(), 9.0, Act::Open(What::Menu(Menu::Letters))).detail = tr("Go to a letter").into();
                    ui.text(&l.to_string(), r.inset(18.0, 0.0), 12.5, 600, c.dim);
                }
                Row::Folder { name, count, open } => {
                    ui.spot(r, &name, 12.0, Act::AppFolder(name.clone())).role = Role::Toggle(open);
                    ui.p.icon(g::FOLDER, pic, 20.0, c.accent);
                    ui.p.icon(if open { g::UP } else { g::DOWN }, rect(r.right() - 34.0, r.y, 24.0, r.h), 11.0, c.dim);
                    ui.right(&count.to_string(), rect(r.right() - 84.0, r.y, 46.0, r.h), 12.0, 400, c.faint);
                    ui.text(&name, rect(text.x, r.y, text.w - 80.0, r.h), 13.0, 400, c.text);
                }
                Row::App { at, inside } => {
                    let app = all[at];
                    let by = if inside { 32.0 } else { 0.0 };
                    let r = rect(r.x + by, r.y, r.w - by, r.h);
                    ui.spot(r, &app.name, 12.0, Act::Launch(app.id.clone())).alt = Act::Open(What::Menu(Menu::StartApp(app.id.clone())));
                    app_icon(ui, pic.offset(by, 0.0), &app.id);
                    ui.text(&app.name, rect(text.x + by, r.y, text.w - by, r.h), 13.0, 400, c.text);
                }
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
    ui.p.stroke(hero, 18.0, 0.75, tint.mix(c.rim.0, 0.55).alpha(if c.dark { 0.24 } else { 0.45 }));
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
            ui.p.stroke(q, 14.0, 0.75, c.rim.0.alpha(if c.dark { 0.09 } else { 0.55 }));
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

    if !st.phone_photos.is_empty() && a.h >= 96.0 {
        // Anchor at the foot so a late thumbnail cannot move a notification under the pointer.
        let mut photos = a.cut_bottom(96.0);
        let mut heading = photos.cut_top(26.0).inset(4.0, 0.0);
        if st.cfg.search.blur_phone_photos {
            ui.p.icon(g::LOCK, heading.cut_right(16.0), 12.0, c.dim);
        }
        ui.text(tr("Photos"), heading, 12.0, 600, c.dim);
        let row = photos.cut_top(62.0);
        for (i, ((path, bmp), tile)) in st.phone_photos.iter().zip(row.columns(4, 8.0)).enumerate() {
            ui.p.image(bmp, tile, 11.0, 1.0);
            ui.p.stroke(tile, 11.0, 0.75, c.line);
            ui.spot(tile, &format!("{} {}", tr("Photos"), i + 1), 11.0, Act::Url(path.clone()));
        }
    }

    // Use the gap above Photos. Keep room for at least one notification on short screens.
    if phone.connected && a.h >= 44.0 {
        let reserved = if phone.recent.is_empty() { 0.0 } else { 28.0 + phone.recent.len() as f32 * 48.0 };
        let count = call_rows(a.h, reserved, st.phone_calls.len());
        if count > 0 {
            let mut calls = a.cut_bottom(count as f32 * 44.0);
            for i in 0..count {
                let row = calls.cut_top(44.0).inset(0.0, 2.0);
                ui.p.fill(row, 12.0, c.card);
                let mut line = row.inset(10.0, 0.0);
                ui.p.icon(g::CALL, line.cut_left(20.0), 14.0, c.accent);
                line.cut_left(8.0);
                let label = if let Some((name, time)) = st.phone_calls.get(i) {
                    ui.right(time, line.cut_right(92.0), 11.0, 400, c.dim);
                    ui.text(name, line, 12.5, 600, c.text);
                    format!("{} {name} {time}", tr("Calls"))
                } else {
                    ui.text(tr("Calls"), line, 12.5, 600, c.text);
                    ui.right(tr("Open Phone Link"), line, 11.0, 400, c.dim);
                    format!("{} {}", tr("Calls"), tr("Open Phone Link"))
                };
                ui.spot(row, &label, 12.0, Act::Url("ms-phone:calling".into()));
            }
        }
    }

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
            ui.p.stroke(group, 14.0, 0.75, c.rim.0.alpha(if c.dark { 0.08 } else { 0.5 }));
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

fn call_rows(space: f32, reserved: f32, calls: usize) -> usize {
    let spare = ((space - reserved) / 44.0) as usize;
    let minimum = usize::from(calls > 0 && space >= 126.0);
    spare.max(minimum).min(calls.clamp(1, 3))
}

fn results(ui: &mut Ui, mut a: Rect) {
    let (st, c) = (ui.st, ui.c);
    let mut foot = a.cut_bottom(20.0);
    for (key, what) in [("Enter", tr("Open")), ("Ctrl + Enter", tr("As administrator")), ("↑ ↓", tr("Choose")), ("Esc", tr("Close"))] {
        let w = ui.p.measure(key, 11.0, 600) + 12.0;
        let k = foot.cut_left(w);
        ui.plate(k, 6.0, c.track);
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

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::Config;

    fn state(cfg: Config) -> State {
        State::new(cfg, smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: "en", accent: None })
    }

    #[test]
    fn calls_use_spare_space_without_expanding_start() {
        assert_eq!(call_rows(217.0, 172.0, 3), 1);
        assert_eq!(call_rows(296.0, 172.0, 3), 2);
        assert_eq!(call_rows(88.0, 172.0, 3), 0);
        assert_eq!(call_rows(217.0, 172.0, 0), 1);
    }

    #[test]
    fn start_keeps_its_first_frame_size_as_phone_and_files_arrive() {
        let mut st = state(Config::default());
        st.cfg.search.phone_link = true;
        st.cfg.search.recent = true;
        st.phone_slot = true;
        let ctx = Ctx { apps: 0, monitor: 0, w: 1440.0, h: 810.0 };
        let first = size(&st, ctx);
        assert!(first.0 > 900.0);
        let before = list_height(&st);
        st.phone = Some(PhoneState::sample());
        st.recent = vec![(String::new(), String::new()); 6];
        assert_eq!(size(&st, ctx), first);
        assert!(list_height(&st) > before);
        st.start_list_height = Some(shown_height(&st));
        st.recent_more = true;
        st.taskbar_pins = (0..20).map(|i| i.to_string()).collect();
        assert_eq!(size(&st, ctx), first);
    }

    #[test]
    fn start_in_the_middle_keeps_its_field_in_place_and_off_the_bar() {
        let mut cfg = Config::default();
        cfg.search.start_at = StartAt::Middle;
        let mut st = state(cfg);
        st.taskbar_pins = (0..20).map(|i| i.to_string()).collect();
        for size in [StartSize::Small, StartSize::Normal, StartSize::Large] {
            st.cfg.search.start_size = size;
            for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (960.0, 540.0)] {
                let ctx = Ctx { apps: 0, monitor: 0, w, h };
                st.drafts.clear();
                let start = middle(&st, ctx, super::size(&st, ctx));
                st.drafts.insert(Field::Search, smooth_core::edit::TextBox::new("notes"));
                let search = middle(&st, ctx, super::size(&st, ctx));
                assert!(start.x >= 0.0 && start.right() <= w && start.bottom() <= h - 60.0, "{start:?} on {w}x{h}");
                assert!(search.bottom() <= h && search.y <= start.y, "{search:?} on {w}x{h}");
                assert!(h < 600.0 || search.y == start.y);
            }
        }
    }
    #[test]
    fn a_letter_leads_to_where_its_apps_are() {
        let mut st = state(Config::default());
        st.apps = ["Alpha", "Beta", "Bravo", "Calc", "Delta", "Echo", "Fax", "Golf"].map(|n| smooth_platform::apps::App { id: n.into(), name: n.into(), ..Default::default() }).into();
        let top = pins_height(&st, usize::MAX) + recent_apps_height(&st) + HEADING;
        assert_eq!(letters(&st).iter().find(|l| l.0 == 'G'), Some(&('G', top + TILE)));
        st.cfg.search.apps_as = AppsAs::List;
        let top = top + JUMP_H;
        assert_eq!(letters(&st)[1], ('B', top + LETTER + APP));
        assert_eq!(list_height(&st), top + 7.0 * LETTER + 7.0 * APP);
        st.cfg.search.hidden = vec!["Alpha".into()];
        assert_eq!(letters(&st)[0], ('B', top));
        (st.cfg.search.pinned, st.cfg.search.all_apps) = (false, false);
        assert_eq!(list_height(&st), recent_apps_height(&st));
        st.cfg.search.recent_apps = false;
        assert_eq!(list_height(&st), 0.0);
    }

    #[test]
    fn folder_previews_centre_each_row_inside_the_tile() {
        let r = rect(31.5, 72.0, ICON_SIZE, ICON_SIZE);
        for count in 1..=4 {
            let icons: Vec<_> = (0..count).map(|i| miniature(r, count, i)).collect();
            for row in icons.chunks(2) {
                assert_eq!((row[0].x + row.last().unwrap().right()) / 2.0, r.cx());
                if row.len() == 2 {
                    assert!(row[0].right() <= row[1].x);
                }
            }
            assert_eq!((icons[0].y + icons.last().unwrap().bottom()) / 2.0, r.cy());
            if count > 2 {
                assert!(icons[0].bottom() < icons[2].y);
            }
        }
    }
}
