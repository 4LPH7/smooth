//! Read-only reader for Windows Phone Link's local `StartMenuCompanion.json` card.
//!
//! Reads the companion card on demand. Windows provides thumbnails for shared camera photos.
use smooth_core::phone::{self, PhoneState, MAX_CARD_BYTES};
use std::path::PathBuf;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;

fn package_dir() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Packages");
    let exact = base.join("Microsoft.YourPhone_8wekyb3d8bbwe");
    if exact.is_dir() {
        return Some(exact);
    }
    std::fs::read_dir(base).ok()?.flatten().find(|e| e.file_name().to_string_lossy().starts_with("Microsoft.YourPhone_")).map(|e| e.path())
}

fn card_path() -> Option<PathBuf> {
    let p = package_dir()?.join("LocalState").join("StartMenu").join("StartMenuCompanion.json");
    p.is_file().then_some(p)
}

pub fn has_card() -> bool {
    card_path().is_some()
}

/// Only the paired device's shared camera roll. Never treat the card's display name as a path.
pub fn camera_photos(name: &str) -> Vec<String> {
    let Some(profile) = std::env::var_os("USERPROFILE") else { return vec![] };
    let Ok(mut devices) = std::fs::read_dir(PathBuf::from(profile).join("CrossDevice")) else { return vec![] };
    let Some(device) = devices.find_map(|d| d.ok().filter(|d| d.file_name() == std::ffi::OsStr::new(name))) else { return vec![] };
    let Ok(files) = std::fs::read_dir(device.path().join("storage/DCIM/Camera")) else { return vec![] };
    newest(files.flatten())
}

fn newest(files: impl Iterator<Item = std::fs::DirEntry>) -> Vec<String> {
    let mut photos = Vec::with_capacity(5);
    for entry in files {
        let path = entry.path();
        let Some(ext) = path.extension().and_then(|s| s.to_str()) else { continue };
        if !["jpg", "jpeg", "heic", "heif", "png", "webp"].iter().any(|e| ext.eq_ignore_ascii_case(e)) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(time) = meta.modified() else { continue };
        if meta.is_file() && !meta.is_symlink() {
            photos.push((time, path));
            photos.sort_unstable_by(|a, b| b.cmp(a));
            photos.truncate(4);
        }
    }
    photos.into_iter().filter_map(|(_, p)| p.into_os_string().into_string().ok()).collect()
}

/// In private mode only the blurred colour swatch leaves the worker.
pub fn thumbnail(path: &str, blur: bool) -> Option<crate::image::Pixels> {
    let size = if blur { 48 } else { 192 };
    let image = crate::apps::thumbnail(path, size).or_else(|| crate::image::load(path, size as u32).ok())?;
    if !blur {
        return Some(image);
    }
    let mut preview = image.shrink(12, 12);
    preview.blur(3);
    Some(preview)
}

/// Read only visible Phone Link call history. Pair fields within a row so virtualized
/// or partially populated items never associate a caller with another call's time.
pub fn recent_calls() -> Option<Vec<(String, String)>> {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Accessibility::*;
    let window = crate::wins::all().into_iter().find(|&h| unsafe {
        windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(h).as_bool()
            && crate::util::process_path(crate::wins::pid(h)).is_some_and(|path| path.to_ascii_lowercase().ends_with(r"\phoneexperiencehost.exe"))
    })?;
    unsafe {
        let ui: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let root = ui.ElementFromHandle(window).ok()?;
        let by_id = |id: &str| ui.CreatePropertyCondition(UIA_AutomationIdPropertyId, &id.into()).ok();
        let history = root.FindFirst(TreeScope_Descendants, &by_id("CallHistory")?).ok()?;
        let item = ui.CreatePropertyCondition(UIA_ControlTypePropertyId, &UIA_ListItemControlTypeId.0.into()).ok()?;
        let rows = history.FindAll(TreeScope_Descendants, &item).ok()?;
        let name = by_id("CallLogsDisplayName")?;
        let time = by_id("CallLogTime")?;
        let mut calls = Vec::new();
        for i in 0..rows.Length().ok()?.min(3) {
            let row = rows.GetElement(i).ok()?;
            let field = |condition: &IUIAutomationCondition| {
                let text = row.FindFirst(TreeScope_Descendants, condition).ok()?.CurrentName().ok()?.to_string();
                let text: String = text.trim().chars().filter(|c| !c.is_control()).take(80).collect();
                (!text.is_empty()).then_some(text)
            };
            if let (Some(n), Some(t)) = (field(&name), field(&time)) {
                calls.push((n, t));
            }
        }
        Some(calls)
    }
}

/// Whether Windows Phone Link is installed for this user.
pub fn installed() -> bool {
    package_dir().is_some()
}

fn phone_host_running() -> bool {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let name = crate::util::text(&entry.szExeFile);
                if name.eq_ignore_ascii_case("PhoneExperienceHost.exe") {
                    found = true;
                    break;
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// Read the current Phone Link companion state once, on demand.
pub fn read() -> Option<PhoneState> {
    if !phone_host_running() {
        return None;
    }
    let path = card_path()?;
    let meta = std::fs::metadata(&path).ok()?;
    if meta.len() > MAX_CARD_BYTES {
        return None;
    }
    let raw = std::fs::read_to_string(&path).ok()?;
    phone::parse(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "reads local Phone Link companion card"]
    fn live_companion_card_parses_redacted() {
        let host = phone_host_running();
        let has_card = card_path().is_some();
        let parsed = read();
        println!("installed={} host={} has_card={} parsed={}", installed(), host, has_card, parsed.is_some());
        if let Some(st) = parsed {
            let all_ms_phone = st.actions.iter().all(|a| a.url.starts_with("ms-phone:")) && st.recent.iter().all(|r| r.url.starts_with("ms-phone:"));
            let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
            let photos = camera_photos(&st.name);
            let loaded = photos.iter().filter_map(|p| thumbnail(p, true)).inspect(|p| assert!(p.w <= 12 && p.h <= 12)).count();
            println!("camera_photos={} thumbnails={loaded}", photos.len());
            assert!(photos.len() <= 4);
            let raw_wall_len = st.wallpaper.as_ref().map(Vec::len).unwrap_or(0);
            let raw_icons = st.recent.iter().filter(|r| r.icon.is_some()).count();
            let wall_res = st.wallpaper.as_deref().map(|b| crate::image::decode(b, 256));
            let wall_dim = match &wall_res {
                Some(Ok(p)) => format!("{}x{}", p.w, p.h),
                Some(Err(e)) => format!("err:{:?}", e.code()),
                None => "none".into(),
            };
            let recent_icons = st.recent.iter().filter(|r| r.icon.as_deref().is_some_and(|b| crate::image::decode(b, 96).is_ok())).count();
            println!(
                "name_len={} connected={} has_battery={} charging={} raw_wall_len={} wall={} actions={} recent={} raw_icons={} recent_icons={} all_ms_phone={}",
                st.name.chars().count(),
                st.connected,
                st.battery.is_some(),
                st.charging,
                raw_wall_len,
                wall_dim,
                st.actions.len(),
                st.recent.len(),
                raw_icons,
                recent_icons,
                all_ms_phone
            );
            assert!(all_ms_phone);
        }
    }
}
