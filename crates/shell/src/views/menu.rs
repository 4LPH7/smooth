//! Right-click menus.
use crate::search;
use crate::state::*;
use crate::ui::*;
use smooth_compose::painter::Shared;
use smooth_core::i18n::tr;
use smooth_core::rect;
use smooth_core::removal::{self, Remove};
use smooth_core::stash::StashKind;

struct Item {
    glyph: char,
    label: String,
    hint: Option<&'static str>,
    act: Act,
    bad: bool,
    sub: bool,
}
const ROW: f32 = 34.0;
const HINT: f32 = 12.0;
const GAP: f32 = 9.0;
/// Marks a line that only says something.
const QUESTION: char = ' ';
/// Leaves the place of the icon empty.
const NONE: char = '\0';

/// Names what the uninstaller belongs to, which may be more than the app that was clicked.
pub fn question(st: &State, id: &str) -> String {
    let name = match st.app(id).map(|a| &a.remove) {
        Some(Remove::Entry(e)) => removal::title(&st.app_name(id), e),
        _ => st.app_name(id),
    };
    tr("Uninstall {}?").replace("{}", &name)
}
fn tool_group(t: smooth_core::sysmenu::Tool) -> u8 {
    use smooth_core::sysmenu::Tool::*;
    match t {
        TaskManager | WindowsSettings | FileExplorer | Search | Run => 1,
        Power | ShowDesktop => 2,
        _ => 0,
    }
}

/// Resolve a `Win+X` tool directly to its `Act` for fast keyboard access (`Win+X, U, U`, `Win+X, T`, etc.).
pub fn tool_action(t: smooth_core::sysmenu::Tool, st: &State) -> Act {
    use smooth_core::sysmenu::Tool::*;
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let msc = |name| Act::Url(format!(r"{root}\System32\{name}"));
    match t {
        InstalledApps => Act::Url("ms-settings:appsfeatures".into()),
        MobilityCenter if st.battery.is_some() => msc("mblctr.exe"),
        MobilityCenter => Act::None,
        PowerSettings => Act::Url("ms-settings:powersleep".into()),
        EventViewer => msc("eventvwr.msc"),
        System => Act::Url("ms-settings:about".into()),
        DeviceManager => msc("devmgmt.msc"),
        NetworkSettings => Act::Url("ms-settings:network".into()),
        DiskManagement => msc("diskmgmt.msc"),
        ComputerManagement => msc("compmgmt.msc"),
        ControlPanel => msc("control.exe"),
        Terminal => Act::Terminal(false),
        TerminalAdmin => Act::Terminal(true),
        TaskManager => msc("taskmgr.exe"),
        WindowsSettings => Act::Url("ms-settings:".into()),
        FileExplorer => Act::Url(format!(r"{root}\explorer.exe")),
        Search => Act::Open(What::Start),
        Run => Act::RunDialog,
        Power => Act::SubMenu(Menu::Power),
        ShowDesktop => Act::ShowDesktop,
    }
}

fn tool_item(t: smooth_core::sysmenu::Tool, i: &impl Fn(char, &str, Act) -> Option<Item>, sub: &impl Fn(char, &str, Act) -> Option<Item>) -> Option<Item> {
    use smooth_core::sysmenu::Tool::*;
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let msc = |name| Act::Url(format!(r"{root}\System32\{name}"));
    match t {
        InstalledApps => i(g::GRID, tr("Installed apps"), Act::Url("ms-settings:appsfeatures".into())),
        MobilityCenter => i(g::BATTERY[8], tr("Mobility Center"), msc("mblctr.exe")),
        PowerSettings => i(g::BOLT, tr("Power settings"), Act::Url("ms-settings:powersleep".into())),
        EventViewer => i(g::FILE, tr("Event Viewer"), msc("eventvwr.msc")),
        System => i(g::INFO, tr("System"), Act::Url("ms-settings:about".into())),
        DeviceManager => i(g::CPU, tr("Device Manager"), msc("devmgmt.msc")),
        NetworkSettings => i(g::NETWORK, tr("Network settings"), Act::Url("ms-settings:network".into())),
        DiskManagement => i(g::DISK, tr("Disk Management"), msc("diskmgmt.msc")),
        ComputerManagement => i(g::SCREEN, tr("Computer Management"), msc("compmgmt.msc")),
        ControlPanel => i(g::APPS, tr("Control Panel"), msc("control.exe")),
        Terminal => i(g::CODE, tr("Terminal"), Act::Terminal(false)),
        TerminalAdmin => i(g::SHIELD, tr("Terminal (Admin)"), Act::Terminal(true)),
        TaskManager => i(g::SPEED, tr("Task Manager"), msc("taskmgr.exe")),
        WindowsSettings => i(g::SETTINGS, tr("Windows settings"), Act::Url("ms-settings:".into())),
        FileExplorer => i(g::FOLDER, tr("File Explorer"), Act::Url(format!(r"{root}\explorer.exe"))),
        Search => i(g::SEARCH, tr("Search"), Act::Open(What::Start)),
        Run => i(g::WINDOW, tr("Run"), Act::RunDialog),
        Power => sub(g::POWER, tr("Power"), Act::SubMenu(Menu::Power)),
        ShowDesktop => i(g::HIDE, tr("Show desktop"), Act::ShowDesktop),
    }
    .map(|mut it| {
        it.hint = smooth_core::sysmenu::shortcut(t);
        it
    })
}

fn group_tools(tools: &[smooth_core::sysmenu::Tool], i: &impl Fn(char, &str, Act) -> Option<Item>, sub: &impl Fn(char, &str, Act) -> Option<Item>) -> Vec<Option<Item>> {
    let mut out = Vec::with_capacity(tools.len() + 2);
    let mut prev = None;
    for &t in tools {
        let g = tool_group(t);
        if prev.is_some_and(|p| p != g) {
            out.push(None);
        }
        out.push(tool_item(t, i, sub));
        prev = Some(g);
    }
    out
}

fn items(st: &State, monitor: isize, m: &Menu) -> Vec<Option<Item>> {
    let i = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), hint: None, act, bad: false, sub: false });
    let sub = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), hint: None, act, bad: false, sub: true });
    let bad = |glyph, label: &str, act| Some(Item { glyph, label: label.into(), hint: None, act, bad: true, sub: false });
    match m {
        Menu::App(id) => {
            let t = st.tasks.iter().find(|t| t.id == *id);
            let windows = st.windows_on(id, monitor).len();
            let open = windows > 0;
            let game = id.starts_with("steam:");
            let mut v = vec![];
            if open && !game {
                v.push(i(g::ADD, tr("New window"), Act::NewWindow(id.clone())));
            } else if !open {
                v.push(i(g::WINDOW, tr("Open"), Act::Launch(id.clone())));
            }
            if !game {
                v.push(i(g::SHIELD, tr("Run as administrator"), Act::Admin(id.clone())));
            }
            v.extend(search::place(st, id).map(|(glyph, label, act)| i(glyph, label, act)));
            if windows > 1 {
                // The way to them without a mouse to hover with.
                v.push(i(g::APPS, tr("All windows"), Act::Windows(id.clone())));
            }
            v.push(None);
            v.push(if t.is_some_and(|t| t.pinned) { i(g::UNPIN, tr("Unpin from the bar"), Act::Unpin(id.clone())) } else { i(g::PIN, tr("Pin to the bar"), Act::Pin(id.clone())) });
            v.push(if st.cfg.bar.icons.contains_key(id) { i(g::RESTART, tr("Original icon"), Act::ResetIcon(id.clone())) } else { i(g::PICTURE, tr("Change icon…"), Act::ChooseIcon(id.clone())) });
            v.push(i(g::HIDE, tr("Hide from the bar"), Act::HideApp(id.clone())));
            if open {
                v.push(None);
                v.push(i(g::CLOSE, if windows > 1 { tr("Close all windows") } else { tr("Close") }, Act::CloseApp(id.clone())));
                // Explorer is also the desktop.
                if !id.eq_ignore_ascii_case(smooth_core::tasks::EXPLORER) {
                    v.push(bad(g::STOP, tr("End task"), Act::EndTask(id.clone())));
                }
            }
            v
        }
        Menu::StartApp(id) | Menu::RecentApp(id) => {
            let [run, pins, gone] = search::with_app(st, id);
            let mut v = vec![i(g::WINDOW, tr("Open"), Act::Launch(id.clone()))];
            v.extend(run.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            v.push(None);
            v.extend(pins.into_iter().map(|(glyph, label, act)| i(glyph, label, act)));
            if matches!(m, Menu::RecentApp(_)) {
                v.push(None);
                v.push(i(g::CLOSE, tr("Remove from recent"), Act::RecentRemove(id.clone(), false)));
                v.push(i(g::HIDE, tr("Remove permanently"), Act::RecentRemove(id.clone(), true)));
            }
            if !gone.is_empty() {
                v.push(None);
                v.extend(gone.into_iter().map(|(glyph, label, act)| bad(glyph, label, act)));
            }
            v
        }
        Menu::Uninstall(id) => {
            // The question comes first, right under the pointer, so a second click hits nothing.
            let first = Item { glyph: QUESTION, label: question(st, id), hint: None, act: Act::None, bad: false, sub: false };
            vec![Some(first), None, bad(g::DELETE, tr("Uninstall"), Act::Uninstall(id.clone())), i(g::CLOSE, tr("Cancel"), Act::None)]
        }
        Menu::File(path) => {
            vec![i(g::WINDOW, tr("Open"), Act::Url(path.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(path.clone())), i(g::COPY, tr("Copy the path"), Act::Copy(path.clone()))]
        }
        Menu::Bar(island) => {
            let mut v = vec![];
            if st.update.newer().is_some() {
                v.extend([i(g::DOWNLOAD, tr("Update Smooth"), Act::Open(What::Update)), None]);
            }
            if let Some(isl) = island {
                let tools = smooth_core::sysmenu::island_tools(*isl, &st.cfg.bar.order, st.battery.is_some());
                if !tools.is_empty() {
                    v.extend(tools.into_iter().map(|t| tool_item(t, &i, &sub)));
                    v.push(None);
                }
            }
            v.extend([i(g::SETTINGS, tr("Settings"), Act::Open(What::Settings(Page::General))), i(g::APPS, tr("What is on the bar"), Act::Open(What::Settings(Page::Bar))), None]);
            if matches!(island, None | Some(smooth_core::config::Island::Pill)) {
                v.push(sub(g::CODE, tr("System tools"), Act::SubMenu(Menu::SystemAll)));
            }
            if !matches!(island, Some(smooth_core::config::Island::ShowDesktop)) && !st.cfg.bar.order.contains(&smooth_core::config::Island::ShowDesktop) {
                v.push(i(g::HIDE, tr("Show desktop"), Act::ShowDesktop));
            }
            v.extend([i(g::RESTART, tr("Restart Explorer"), Act::RestartExplorer), None, i(g::CLOSE, tr("Quit"), Act::Quit)]);
            v
        }
        Menu::System => {
            let (tools, moved) = smooth_core::sysmenu::start_tools(&st.cfg.bar.order, st.battery.is_some());
            let mut v = group_tools(&tools, &i, &sub);
            if moved {
                v.push(None);
                v.push(sub(g::MORE, tr("System tools"), Act::SubMenu(Menu::SystemMore)).map(|mut it| {
                    it.hint = Some("P");
                    it
                }));
            }
            v
        }
        Menu::SystemMore => {
            let tools = smooth_core::sysmenu::other_tools(&st.cfg.bar.order, st.battery.is_some());
            group_tools(&tools, &i, &sub)
        }
        Menu::SystemAll => {
            let tools = smooth_core::sysmenu::all_tools(st.battery.is_some());
            group_tools(&tools, &i, &sub)
        }
        Menu::Language => {
            let now = st.cfg.general.language.as_str();
            let line = |code: &str, label: &str| {
                let chosen = code.to_string();
                let act = Act::Set(std::rc::Rc::new(move |c: &mut smooth_core::config::Config| c.general.language = chosen.clone()));
                i(if now == code { g::CHECK } else { NONE }, label, act)
            };
            let mut v = vec![line(smooth_core::i18n::AUTO, tr("Auto"))];
            v.extend(smooth_core::i18n::locales().iter().map(|l| line(l.code, l.name())));
            v
        }
        Menu::Power => {
            let p = |glyph, label: &str, key: &'static str, s| Some(Item { glyph, label: label.into(), hint: Some(key), act: Act::Session(s), bad: false, sub: false });
            vec![
                p(g::LOCK, tr("Lock"), "L", Session::Lock),
                p(g::MOON, tr("Sleep"), "S", Session::Sleep),
                p(g::SIGN_OUT, tr("Sign out"), "I", Session::SignOut),
                None,
                p(g::RESTART, tr("Restart"), "R", Session::Restart),
                p(g::POWER, tr("Shut down"), "U", Session::ShutDown),
            ]
        }
        Menu::Tray(pid, key) => {
            let (glyph, label) = if st.cfg.bar.tray_pins.contains(key) { (g::UNPIN, tr("Unpin from the bar")) } else { (g::PIN, tr("Pin to the bar")) };
            let mut rows = vec![i(glyph, label, super::quick::toggle_pin(key.clone()))];
            if let Some(pid) = pid {
                rows.push(bad(g::STOP, tr("End task"), Act::EndProcess(*pid)));
            }
            rows
        }
        Menu::Stash(id) => {
            let Some(x) = st.stash.items.iter().find(|i| i.id == *id) else { return vec![] };
            let mut v = vec![
                i(g::PASTE, tr("Paste"), Act::Paste(*id)),
                i(g::COPY, tr("Copy"), Act::StashCopy(*id)),
                i(if x.pinned { g::UNPIN } else { g::PIN }, if x.pinned { tr("Unpin") } else { tr("Keep") }, Act::StashPin(*id)),
                None,
            ];
            match &x.kind {
                StashKind::Files(f) => {
                    if let Some(f) = f.first() {
                        v.push(i(g::WINDOW, tr("Open"), Act::Url(f.clone())));
                        v.push(i(g::FOLDER, tr("Show in folder"), Act::Reveal(f.clone())));
                    }
                }
                StashKind::Text(_) if x.link().is_some() => v.extend(x.link().map(|l| i(g::GLOBE, tr("Open link"), Act::Url(l.into())))),
                StashKind::Image(p) => {
                    v.extend([i(g::WINDOW, tr("Open"), Act::Url(p.clone())), i(g::EDIT, tr("Draw on it"), Act::Edit(p.clone())), i(g::FOLDER, tr("Show in folder"), Act::Reveal(p.clone()))])
                }
                _ => {}
            }
            if v.last().is_some_and(|l| l.is_some()) {
                v.push(None);
            }
            v.push(bad(g::DELETE, tr("Delete"), Act::StashDelete(*id)));
            v
        }
    }
}

fn row_height(ctx: Ctx, items: &[Option<Item>]) -> f32 {
    let count = items.iter().flatten().count().max(1) as f32;
    let room = ctx.h - crate::layout::STRIP - 26.0 - (items.len() as f32 - count) * GAP;
    (room / count).floor().clamp(20.0, ROW)
}

pub fn size(st: &State, sh: &Shared, ctx: Ctx, m: &Menu) -> (f32, f32) {
    let v = items(st, ctx.monitor, m);
    let extra = if v.iter().flatten().any(|i| i.sub) { 18.0 } else { 0.0 };
    let w = v.iter().flatten().map(|i| {
        let base = sh.measure(&i.label, 13.0, if i.glyph == QUESTION { 600 } else { 400 }, None).0 - if i.glyph == QUESTION { 28.0 } else { 0.0 };
        let hint = i.hint.map_or(0.0, |h| sh.measure(h, HINT, 400, None).0 + 22.0);
        base + hint
    });
    let w = w.fold(120.0, f32::max).min(360.0);
    let row = row_height(ctx, &v);
    (w.ceil() + 68.0 + extra, v.iter().map(|i| if i.is_some() { row } else { GAP }).sum::<f32>() + 14.0)
}

pub fn draw(ui: &mut Ui, m: &Menu) {
    let c = ui.c;
    let mut a = ui.p.area().inset(7.0, 7.0);
    let items = items(ui.st, ui.ctx.monitor, m);
    let row = row_height(ui.ctx, &items);
    for i in items {
        let Some(i) = i else {
            let r = a.cut_top(GAP);
            ui.p.fill(rect(r.x + 8.0, r.cy() - 0.5, r.w - 16.0, 1.0), 0.0, c.line);
            continue;
        };
        let r = a.cut_top(row);
        if i.glyph == QUESTION {
            ui.text(&i.label, r.inset(11.0, 0.0), 13.0, 600, c.text);
            continue;
        }
        let active = matches!(&i.act, Act::SubMenu(sub_m) if ui.st.active_sub.as_ref() == Some(sub_m));
        if active {
            ui.p.fill(r, 11.0, c.glow);
            ui.p.fill(rect(r.x + 4.0, r.cy() - 7.0, 2.5, 14.0), 1.25, c.accent);
        }
        let spot = ui.spot(r, &i.label, 11.0, i.act);
        if let Some(h) = i.hint {
            spot.detail = h.to_owned();
        }
        let mut q = r.inset(11.0, 0.0);
        let col = if i.bad { c.bad } else { c.text };
        let place = q.cut_left(16.0);
        if i.glyph != NONE {
            ui.p.icon(i.glyph, place, 14.0, if i.bad { c.bad } else { c.dim });
        }
        q.cut_left(12.0);
        let hint = if active { c.text } else { c.dim };
        if i.sub {
            ui.p.icon(g::RIGHT, q.cut_right(14.0), 11.0, hint);
            q.cut_right(4.0);
        }
        if let Some(h) = i.hint {
            let hw = ui.p.measure(h, HINT, 400) + 4.0;
            ui.right(h, q.cut_right(hw), HINT, 400, hint);
            q.cut_right(8.0);
        }
        ui.text(&i.label, q, 13.0, 400, col);
    }
}
