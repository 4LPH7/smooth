//! Read-only reader for Windows Phone Link's local `StartMenuCompanion.json` card.
//!
//! Never polls, never touches the network, and drops the card when Phone Link is not running.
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
