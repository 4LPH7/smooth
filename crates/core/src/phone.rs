//! Fail-closed parser for Windows Phone Link's `StartMenuCompanion.json` Adaptive Card.
//!
//! Only `ms-phone:` actions are kept; any other scheme or malformed payload is dropped.
use serde_json::Value;

/// Hard cap before reading the companion file from disk.
pub const MAX_CARD_BYTES: u64 = 512 * 1024;
/// Hard cap for the embedded phone wallpaper image bytes.
pub const MAX_WALLPAPER_BYTES: usize = 128 * 1024;
/// Hard cap for an embedded recent-notification app icon.
pub const MAX_ICON_BYTES: usize = 32 * 1024;
const MAX_URL_LEN: usize = 512;
const MAX_TEXT_LEN: usize = 96;
const MAX_ACTIONS: usize = 4;
const MAX_RECENT: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionKind {
    Messages,
    Calls,
    Photos,
    Files,
    Notifications,
    Settings,
    Open,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneAction {
    pub kind: ActionKind,
    pub label: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneItem {
    pub kind: ActionKind,
    pub title: String,
    pub sub: String,
    pub url: String,
    /// Optional embedded app icon bytes from `StartMenuCompanion.json`.
    pub icon: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhoneState {
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub charging: bool,
    /// Optional embedded phone wallpaper bytes from `StartMenuCompanion.json`.
    pub wallpaper: Option<Vec<u8>>,
    pub actions: Vec<PhoneAction>,
    pub recent: Vec<PhoneItem>,
}

impl PhoneState {
    /// Sample device data for `--render start-phone`.
    pub fn sample() -> PhoneState {
        PhoneState {
            name: "Galaxy S25".into(),
            connected: true,
            battery: Some(84),
            charging: false,
            wallpaper: None,
            actions: default_actions(),
            recent: vec![
                PhoneItem { kind: ActionKind::Messages, title: "Ola".into(), sub: "Are we still meeting at 6?".into(), url: "ms-phone:messages".into(), icon: None },
                PhoneItem { kind: ActionKind::Calls, title: "Missed call".into(), sub: "Alex · 14:20".into(), url: "ms-phone:calling".into(), icon: None },
                PhoneItem { kind: ActionKind::Notifications, title: "Calendar".into(), sub: "Design review in 15 min".into(), url: "ms-phone:phonenotifications".into(), icon: None },
            ],
        }
    }
}

/// Strictly decode `data:image/(png|jpeg|webp);base64,…` up to `max_bytes` (fail-closed).
pub fn decode_data_image(url: &str, max_bytes: usize) -> Option<Vec<u8>> {
    let prefix_len = ["data:image/png;base64,", "data:image/jpeg;base64,", "data:image/jpg;base64,", "data:image/webp;base64,"]
        .into_iter()
        .find(|p| url.as_bytes().get(..p.len()).is_some_and(|head| head.eq_ignore_ascii_case(p.as_bytes())))?
        .len();
    let payload = url.get(prefix_len..)?;
    let max_b64 = max_bytes.checked_mul(4)?.checked_div(3)?.checked_add(8)?;
    if payload.len() > max_b64 {
        return None;
    }
    let val = |b: u8| match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity((payload.len() / 4) * 3);
    let mut q = [0u8; 4];
    let mut n = 0usize;
    let mut pads = 0usize;
    for &b in payload.as_bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            if n < 2 || pads >= 2 {
                return None;
            }
            pads += 1;
            q[n] = 0;
            n += 1;
        } else {
            if pads > 0 {
                return None;
            }
            q[n] = val(b)?;
            n += 1;
        }
        if n == 4 {
            out.push((q[0] << 2) | (q[1] >> 4));
            if pads < 2 {
                out.push((q[1] << 4) | (q[2] >> 2));
            }
            if pads == 0 {
                out.push((q[2] << 6) | q[3]);
            }
            if out.len() > max_bytes {
                return None;
            }
            n = 0;
            pads = 0;
        }
    }
    if n != 0 || out.is_empty() {
        return None;
    }
    Some(out)
}

/// Strictly allow only `ms-phone:` URIs without control characters.
pub fn safe_phone_url(url: &str) -> Option<String> {
    if url.chars().any(char::is_control) {
        return None;
    }
    let u = url.trim();
    if u.len() < 9 || u.len() > MAX_URL_LEN {
        return None;
    }
    u.get(..9).is_some_and(|p| p.eq_ignore_ascii_case("ms-phone:")).then(|| u.to_string())
}

fn classify(url: &str) -> ActionKind {
    let low = url.to_ascii_lowercase();
    if low.starts_with("ms-phone:messages") {
        ActionKind::Messages
    } else if low.starts_with("ms-phone:calling") || low.starts_with("ms-phone:calls") {
        ActionKind::Calls
    } else if low.starts_with("ms-phone:photos") {
        ActionKind::Photos
    } else if low.starts_with("ms-phone:filetransfer") || low.starts_with("ms-phone:send") {
        ActionKind::Files
    } else if low.starts_with("ms-phone:phonenotifications") || low.starts_with("ms-phone:notifications") {
        ActionKind::Notifications
    } else if low.starts_with("ms-phone:settings") {
        ActionKind::Settings
    } else if low.starts_with("ms-phone:") {
        ActionKind::Open
    } else {
        ActionKind::Other
    }
}

fn clip(s: &str) -> String {
    let t = s.trim();
    if t.chars().count() <= MAX_TEXT_LEN {
        t.to_string()
    } else {
        t.chars().take(MAX_TEXT_LEN).collect()
    }
}

fn parse_percent(s: &str) -> Option<u8> {
    let t = s.trim().strip_suffix('%')?.trim();
    let v: u8 = t.parse().ok()?;
    (v <= 100).then_some(v)
}

fn default_label(kind: ActionKind) -> &'static str {
    match kind {
        ActionKind::Messages => "Messages",
        ActionKind::Calls => "Calls",
        ActionKind::Photos => "Photos",
        ActionKind::Files => "Send files",
        ActionKind::Notifications => "Notifications",
        ActionKind::Settings => "Settings",
        _ => "Phone Link",
    }
}

fn default_actions() -> Vec<PhoneAction> {
    vec![
        PhoneAction { kind: ActionKind::Messages, label: "Messages".into(), url: "ms-phone:messages".into() },
        PhoneAction { kind: ActionKind::Calls, label: "Calls".into(), url: "ms-phone:calling".into() },
        PhoneAction { kind: ActionKind::Photos, label: "Photos".into(), url: "ms-phone:photos".into() },
        PhoneAction { kind: ActionKind::Files, label: "Send files".into(), url: "ms-phone:filetransfer".into() },
    ]
}

fn texts_in(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            if m.get("type").and_then(Value::as_str) == Some("TextBlock") {
                if let Some(t) = m.get("text").and_then(Value::as_str) {
                    let s = clip(t);
                    if !s.is_empty() {
                        out.push(s);
                    }
                }
            }
            for k in ["items", "columns", "body"] {
                if let Some(Value::Array(arr)) = m.get(k) {
                    for x in arr {
                        texts_in(x, out);
                    }
                }
            }
        }
        Value::Array(arr) => {
            for x in arr {
                texts_in(x, out);
            }
        }
        _ => {}
    }
}

fn alts_in(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            if m.get("type").and_then(Value::as_str) == Some("Image") {
                if let Some(a) = m.get("altText").and_then(Value::as_str) {
                    out.push(a.to_ascii_lowercase());
                }
            }
            for (_, val) in m {
                alts_in(val, out);
            }
        }
        Value::Array(arr) => {
            for x in arr {
                alts_in(x, out);
            }
        }
        _ => {}
    }
}

fn first_image_in(v: &Value, max_bytes: usize) -> Option<Vec<u8>> {
    match v {
        Value::Object(m) => {
            if m.get("type").and_then(Value::as_str) == Some("Image") {
                if let Some(u) = m.get("url").and_then(Value::as_str) {
                    if let Some(bytes) = decode_data_image(u, max_bytes) {
                        return Some(bytes);
                    }
                }
            }
            for k in ["items", "columns", "body", "images"] {
                if let Some(val) = m.get(k) {
                    if let Some(bytes) = first_image_in(val, max_bytes) {
                        return Some(bytes);
                    }
                }
            }
            None
        }
        Value::Array(arr) => arr.iter().find_map(|x| first_image_in(x, max_bytes)),
        _ => None,
    }
}

/// Phone Link renders the live phone wallpaper as `images[0]` inside a stacked `ImageSet`.
fn phone_wallpaper(v: &Value) -> Option<Vec<u8>> {
    match v {
        Value::Object(m) => {
            if m.get("type").and_then(Value::as_str) == Some("ImageSet") && m.get("stacked").and_then(Value::as_bool) == Some(true) {
                if let Some(url) = m.get("images").and_then(Value::as_array).and_then(|a| a.first()).and_then(|i| i.get("url")).and_then(Value::as_str) {
                    if let Some(bytes) = decode_data_image(url, MAX_WALLPAPER_BYTES) {
                        return Some(bytes);
                    }
                }
            }
            for k in ["body", "columns", "items"] {
                if let Some(val) = m.get(k) {
                    if let Some(bytes) = phone_wallpaper(val) {
                        return Some(bytes);
                    }
                }
            }
            None
        }
        Value::Array(arr) => arr.iter().find_map(phone_wallpaper),
        _ => None,
    }
}

fn walk_select_actions(v: &Value, actions: &mut Vec<PhoneAction>, recent: &mut Vec<PhoneItem>) {
    let Value::Object(m) = v else {
        if let Value::Array(arr) = v {
            for x in arr {
                walk_select_actions(x, actions, recent);
            }
        }
        return;
    };
    if let Some(url) = m.get("selectAction").and_then(|s| s.get("url")).and_then(Value::as_str).and_then(safe_phone_url) {
        let kind = classify(&url);
        let mut texts = Vec::new();
        texts_in(v, &mut texts);
        match kind {
            ActionKind::Messages | ActionKind::Calls | ActionKind::Photos | ActionKind::Files => {
                if texts.len() <= 1 && !actions.iter().any(|a| a.kind == kind) && actions.len() < MAX_ACTIONS {
                    let label = texts.into_iter().next().unwrap_or_else(|| default_label(kind).into());
                    actions.push(PhoneAction { kind, label, url });
                } else if texts.len() >= 2 && recent.len() < MAX_RECENT {
                    let icon = first_image_in(v, MAX_ICON_BYTES);
                    recent.push(PhoneItem { kind, title: texts[0].clone(), sub: texts[1].clone(), url, icon });
                }
            }
            ActionKind::Notifications => {
                if let Some(title) = texts.first() {
                    if recent.len() < MAX_RECENT {
                        let sub = texts.get(1).cloned().unwrap_or_default();
                        let icon = first_image_in(v, MAX_ICON_BYTES);
                        recent.push(PhoneItem { kind, title: title.clone(), sub, url, icon });
                    }
                }
            }
            _ => {}
        }
        // Do not recurse into an interactive row's children to avoid duplicates.
        return;
    }
    for k in ["body", "items", "columns"] {
        if let Some(val) = m.get(k) {
            walk_select_actions(val, actions, recent);
        }
    }
}

/// Parse a `StartMenuCompanion.json` Adaptive Card into `PhoneState`.
/// Returns `None` if malformed or missing a device name.
pub fn parse(raw: &str) -> Option<PhoneState> {
    if raw.len() as u64 > MAX_CARD_BYTES {
        return None;
    }
    let root: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
    let body = root.get("body")?.as_array()?;

    // Device name: first bold TextBlock directly under `body`.
    let name = body
        .iter()
        .find(|el| {
            el.get("type").and_then(Value::as_str) == Some("TextBlock") && el.get("weight").and_then(Value::as_str).is_some_and(|w| w.eq_ignore_ascii_case("bolder") || w.eq_ignore_ascii_case("bold"))
        })
        .and_then(|el| el.get("text"))
        .and_then(Value::as_str)
        .map(clip)
        .filter(|s| !s.is_empty())?;

    let mut all_texts = Vec::new();
    texts_in(&root, &mut all_texts);
    let battery = all_texts.iter().find_map(|t| parse_percent(t));

    let mut alts = Vec::new();
    alts_in(&root, &mut alts);
    let disconnected = alts.iter().any(|a| a.contains("disconnect") || a.contains("offline") || a.contains("not connected"));
    let charging = alts.iter().any(|a| a.contains("charg") && !a.contains("not charg") && !a.contains("discharg"));
    let wallpaper = phone_wallpaper(&Value::Array(body.clone()));

    let mut actions = Vec::new();
    let mut recent = Vec::new();
    walk_select_actions(&Value::Array(body.clone()), &mut actions, &mut recent);
    for fallback in default_actions() {
        if !actions.iter().any(|a| a.kind == fallback.kind) && actions.len() < MAX_ACTIONS {
            actions.push(fallback);
        }
    }
    // Keep canonical Windows order: Messages, Calls, Photos, Send files.
    actions.sort_by_key(|a| match a.kind {
        ActionKind::Messages => 0,
        ActionKind::Calls => 1,
        ActionKind::Photos => 2,
        ActionKind::Files => 3,
        _ => 4,
    });
    if disconnected {
        recent.clear();
    }
    Some(PhoneState { name, connected: !disconnected, battery, charging, wallpaper, actions, recent })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_phone_link_companion_card() {
        let card = r#"{
            "version": "1.1",
            "body": [
                {"type": "TextBlock", "weight": "Bolder", "horizontalAlignment": "Center", "text": "Pixel 9"},
                {"type": "ColumnSet", "columns": [
                    {"type": "Column", "items": [{"type": "Image", "altText": "Connected via Bluetooth"}]},
                    {"type": "Column", "items": [{"type": "Image", "altText": "Battery charging 88%"}]},
                    {"type": "Column", "items": [{"type": "TextBlock", "text": "88%"}]}
                ]},
                {"type": "Container", "items": [
                    {"type": "ColumnSet", "selectAction": {"type": "Action.OpenUrl", "url": "ms-phone:messages?startScenarioId=x"}, "items": [{"type": "TextBlock", "text": "Messages"}]},
                    {"type": "ColumnSet", "selectAction": {"type": "Action.OpenUrl", "url": "ms-phone:calling?startScenarioId=x"}, "items": [{"type": "TextBlock", "text": "Calls"}]},
                    {"type": "ColumnSet", "selectAction": {"type": "Action.OpenUrl", "url": "https://evil.example/pwn"}, "items": [{"type": "TextBlock", "text": "Bad"}]},
                    {"type": "ColumnSet", "selectAction": {"type": "Action.OpenUrl", "url": "ms-phone:phonenotifications?id=1"}, "items": [
                        {"type": "TextBlock", "text": "Signal"},
                        {"type": "TextBlock", "text": "See you at 7"}
                    ]}
                ]}
            ]
        }"#;
        let st = parse(card).unwrap();
        assert_eq!(st.name, "Pixel 9");
        assert!(st.connected);
        assert!(st.charging);
        assert_eq!(st.battery, Some(88));
        assert_eq!(st.actions.len(), 4);
        assert!(st.actions.iter().all(|a| a.url.starts_with("ms-phone:")));
        assert_eq!(st.actions[0].url, "ms-phone:messages?startScenarioId=x");
        assert_eq!(st.recent.len(), 1);
        assert_eq!((st.recent[0].title.as_str(), st.recent[0].sub.as_str()), ("Signal", "See you at 7"));
    }

    #[test]
    fn disconnected_card_clears_recent_and_rejects_bad_urls() {
        let card = r#"{
            "body": [
                {"type": "TextBlock", "weight": "Bolder", "text": "Phone"},
                {"type": "Image", "altText": "Device is disconnected"},
                {"type": "ColumnSet", "selectAction": {"type": "Action.OpenUrl", "url": "ms-phone:phonenotifications?id=1"}, "items": [
                    {"type": "TextBlock", "text": "Mail"},
                    {"type": "TextBlock", "text": "Old message"}
                ]}
            ]
        }"#;
        let st = parse(card).unwrap();
        assert!(!st.connected);
        assert!(st.recent.is_empty());
        assert!(safe_phone_url("cmd.exe").is_none());
        assert!(safe_phone_url("https://example.com").is_none());
        assert!(safe_phone_url("ms-phone:ok\n").is_none());
        assert_eq!(safe_phone_url("ms-phone:photos"), Some("ms-phone:photos".into()));
    }

    #[test]
    fn garbage_returns_none() {
        assert!(parse("").is_none());
        assert!(parse("{}").is_none());
        assert!(parse("not json").is_none());
    }

    #[test]
    fn decodes_wallpaper_and_recent_icon_and_guards_charging() {
        // "hi!" => "aGkh", "\x89PNG" => "iVBORw=="
        let card = r#"{
            "body": [
                {"type": "ColumnSet", "columns": [
                    {"type": "Column", "items": [
                        {"type": "ImageSet", "stacked": true, "images": [
                            {"type": "Image", "url": "data:image/png;base64,aGkh"},
                            {"type": "Image", "url": "data:image/png;base64,iVBORw=="}
                        ]}
                    ]}
                ]},
                {"type": "TextBlock", "weight": "Bolder", "text": "Pixel"},
                {"type": "Image", "altText": "Battery not charging"},
                {"type": "ColumnSet", "selectAction": {"type": "Action.OpenUrl", "url": "ms-phone:phonenotifications?id=2"}, "items": [
                    {"type": "Image", "url": "data:image/png;base64,iVBORw=="},
                    {"type": "TextBlock", "text": "Notes"},
                    {"type": "TextBlock", "text": "Updated"}
                ]}
            ]
        }"#;
        let st = parse(card).unwrap();
        assert!(!st.charging);
        assert_eq!(st.wallpaper.as_deref(), Some(b"hi!".as_slice()));
        assert_eq!(st.recent[0].icon.as_deref(), Some(b"\x89PNG".as_slice()));
        assert!(decode_data_image("data:image/svg+xml;base64,PHN2Zz4=", 1024).is_none());
        assert!(decode_data_image("data:image/png;base64,aGkh", 2).is_none());
        assert!(decode_data_image("data:image/png;base64,aG=h", 1024).is_none());
    }
}
