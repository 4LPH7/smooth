//! Things the user keeps: to-dos, own events, screen time. Plain JSON files, written atomically.
use crate::date::Date;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

/// The text of a file, or `None` if there is no such file. What the program cannot read it would
/// replace with the next save, so a file that is busy is tried again, and one that is not proper
/// text is copied to `.bad` first.
pub fn read(path: &Path) -> Option<String> {
    for wait in [0, 50, 150, 400, 900] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        match std::fs::read(path) {
            Ok(b) => {
                if let Some(b) = b.strip_prefix(&[0xff, 0xfe]) {
                    // What Notepad calls Unicode.
                    return Some(String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()));
                }
                let b = b.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&b);
                if std::str::from_utf8(b).is_err() {
                    let _ = std::fs::copy(path, path.with_extension("bad"));
                }
                return Some(String::from_utf8_lossy(b).into_owned());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => {}
        }
    }
    let _ = std::fs::rename(path, path.with_extension("bad"));
    None
}

/// Reads a file, or gives the default. A file that makes no sense is kept as `.bad`.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Some(text) = read(path) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|_| {
        let _ = std::fs::rename(path, path.with_extension("bad"));
        T::default()
    })
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    write_atomic(path, serde_json::to_string_pretty(value)?.as_bytes())
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    // Or a power cut could leave the new name with nothing behind it.
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// A timer that outlives a restart of the program.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptTimer {
    pub total: i64,
    /// Milliseconds that were left when it was written down.
    pub left: i64,
    /// That moment, in seconds since 1970.
    pub at: i64,
    pub paused: bool,
    pub focus: bool,
}
impl KeptTimer {
    /// Milliseconds left now, if it still runs.
    pub fn now(&self, utc: i64) -> Option<i64> {
        let gone = if self.paused { 0 } else { (utc - self.at).max(0) * 1000 };
        Some(self.left - gone).filter(|l| self.total > 0 && *l > 0)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Todo {
    pub text: String,
    pub done: bool,
    pub day: Date,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnEvent {
    pub title: String,
    pub start: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ScreenTime {
    /// Day → app → seconds.
    pub days: BTreeMap<String, BTreeMap<String, i64>>,
}

impl ScreenTime {
    pub fn add(&mut self, day: Date, app: &str, secs: i64) {
        *self.days.entry(day.key()).or_default().entry(app.to_string()).or_default() += secs;
        let oldest = day.add(-60).key();
        self.days.retain(|k, _| *k >= oldest);
    }
    pub fn total(&self, day: Date) -> i64 {
        self.days.get(&day.key()).map_or(0, |d| d.values().sum())
    }
    pub fn top(&self, day: Date, n: usize) -> Vec<(String, i64)> {
        let mut v: Vec<_> = self.days.get(&day.key()).into_iter().flatten().map(|(a, s)| (a.clone(), *s)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.truncate(n);
        v
    }
    /// Unique app ids ordered from most recent day (then most used that day).
    pub fn recent_ids(&self) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for day in self.days.values().rev() {
            let mut entries: Vec<_> = day.iter().collect();
            entries.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            for (id, _) in entries {
                if !id.is_empty() && seen.insert(id.clone()) {
                    out.push(id.clone());
                }
            }
        }
        out
    }
}

/// Recently launched or focused apps for Start, plus permanently hidden ones.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecentApps {
    /// Most recently used app ids, newest first.
    pub items: Vec<String>,
    /// App ids permanently excluded from Recent apps.
    pub hidden: Vec<String>,
}

impl RecentApps {
    pub const MAX: usize = 24;

    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden.iter().any(|x| x == id)
    }
    /// Move `id` to the front unless it is empty, permanently hidden, or already first.
    pub fn record(&mut self, id: &str) -> bool {
        if id.is_empty() || self.is_hidden(id) || self.items.first().is_some_and(|x| x == id) {
            return false;
        }
        self.items.retain(|x| x != id);
        self.items.insert(0, id.to_owned());
        self.items.truncate(Self::MAX);
        true
    }
    /// Remove `id` once (`permanent = false`) or exclude it permanently (`permanent = true`).
    pub fn remove(&mut self, id: &str, permanent: bool) -> bool {
        let before = self.items.len();
        self.items.retain(|x| x != id);
        let mut changed = self.items.len() != before;
        if permanent && !id.is_empty() && !self.is_hidden(id) {
            self.hidden.push(id.to_owned());
            changed = true;
        }
        changed
    }
    /// Undo a permanent removal so the app can appear in Recent apps again.
    pub fn restore(&mut self, id: &str) -> bool {
        let before = self.hidden.len();
        self.hidden.retain(|x| x != id);
        self.hidden.len() != before
    }
    /// Drop an uninstalled app from both history and exclusions.
    pub fn forget(&mut self, id: &str) -> bool {
        let b1 = self.items.len();
        let b2 = self.hidden.len();
        self.items.retain(|x| x != id);
        self.hidden.retain(|x| x != id);
        self.items.len() != b1 || self.hidden.len() != b2
    }
    /// Seed initial entries (e.g. from screen time) without exceeding `MAX` or re-adding hidden apps.
    pub fn seed(&mut self, ids: impl IntoIterator<Item = String>) -> bool {
        let mut changed = false;
        for id in ids {
            if self.items.len() >= Self::MAX {
                break;
            }
            if id.is_empty() || self.is_hidden(&id) || self.items.iter().any(|x| x == &id) {
                continue;
            }
            self.items.push(id);
            changed = true;
        }
        changed
    }
    pub fn shown(&self, mut has: impl FnMut(&str) -> bool) -> Vec<&str> {
        self.items.iter().map(String::as_str).filter(|id| !self.is_hidden(id) && has(id)).collect()
    }
}

/// Smooth is removed and the settings stay: what nobody would miss goes, copies of what is elsewhere and notes of the program to itself.
pub fn forget(dir: &Path) {
    for f in ["claude.json", "crash.txt", "update.json", "timer.json"] {
        let _ = std::fs::remove_file(dir.join(f));
    }
    let _ = std::fs::remove_dir_all(dir.join("calendars"));
    // Only goes if nothing is left in it.
    let _ = std::fs::remove_dir(dir);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_timer_goes_on() {
        let t = KeptTimer { total: 600, left: 90_000, at: 1000, paused: false, focus: true };
        assert_eq!((t.now(1002), t.now(990), t.now(1090)), (Some(88_000), Some(90_000), None));
        assert_eq!(KeptTimer { paused: true, ..t }.now(5000), Some(90_000));
        assert_eq!(KeptTimer::default().now(0), None);
    }
    #[test]
    fn forgets_only_what_is_not_the_users() {
        let dir = std::env::temp_dir().join(format!("smooth-forget-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("calendars")).unwrap();
        for f in ["claude.json", "crash.txt", "update.json", "calendars/a.ics", "config.toml", "todos.json"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        forget(&dir);
        let mut left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["config.toml", "todos.json"]);
        left.iter().for_each(|f| std::fs::remove_file(dir.join(f)).unwrap());
        forget(&dir);
        assert!(!dir.exists(), "an empty folder is of no use to anyone");
    }
    #[test]
    fn broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-test-{}.json", std::process::id()));
        std::fs::write(&p, "{oops").unwrap();
        let v: Vec<Todo> = load(&p);
        assert!(v.is_empty() && p.with_extension("bad").exists());
        save(&p, &vec![Todo { text: "x".into(), done: true, day: Date::new(2026, 1, 2) }]).unwrap();
        assert_eq!(load::<Vec<Todo>>(&p).len(), 1);
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(p.with_extension("bad"));
    }
    #[test]
    fn reads_what_editors_write() {
        let p = std::env::temp_dir().join(format!("smooth-read-{}.txt", std::process::id()));
        let bad = p.with_extension("bad");
        assert_eq!(read(&p), None);
        for (bytes, text, kept) in [(&b"\xef\xbb\xbf\xc5\xbb"[..], "Ż", false), (b"\xff\xfe\x7b\x01a\0", "Ża", false), (b"a = \xaf", "a = \u{fffd}", true)] {
            std::fs::write(&p, bytes).unwrap();
            assert_eq!((read(&p).as_deref(), bad.exists()), (Some(text), kept));
        }
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(&bad);
    }
    #[test]
    fn screen_time() {
        let mut s = ScreenTime::default();
        let d = Date::new(2026, 12, 24);
        s.add(d.add(-100), "Old", 5);
        s.add(d, "Edge", 60);
        s.add(d, "Notepad", 90);
        s.add(d, "Edge", 60);
        assert_eq!((s.total(d), s.top(d, 1)), (210, vec![("Edge".into(), 120)]));
        assert_eq!(s.days.len(), 1);
    }
    #[test]
    fn recent_apps_tracks_removes_and_blocks() {
        let mut r = RecentApps::default();
        assert!(r.record("a"));
        assert!(!r.record("a"), "already first");
        assert!(!r.record(""));
        assert!(r.record("b"));
        assert!(r.record("a"));
        assert_eq!(r.items, ["a", "b"]);
        // Single removal clears it now, allows it back later.
        assert!(r.remove("a", false));
        assert!(!r.remove("a", false));
        assert_eq!(r.items, ["b"]);
        assert!(r.record("a"));
        assert_eq!(r.items, ["a", "b"]);
        // Permanent removal blocks future records until restored.
        assert!(r.remove("a", true));
        assert!(!r.remove("a", true));
        assert_eq!((r.items.as_slice(), r.hidden.as_slice()), (&["b".to_string()][..], &["a".to_string()][..]));
        assert!(!r.record("a"));
        assert!(r.restore("a"));
        assert!(!r.restore("a"));
        assert!(r.record("a"));
        assert!(r.forget("b"));
        assert_eq!(r.items, ["a"]);
        assert_eq!(r.shown(|id| id == "a"), ["a"]);
        // Cap enforces MAX and seed skips duplicates and hidden items.
        assert!(r.remove("blocked", true));
        assert!(r.seed(["a".to_string(), "blocked".to_string(), "c".to_string()]));
        assert_eq!(r.items, ["a", "c"]);
        for i in 0..30 {
            r.record(&format!("app-{i}"));
        }
        assert_eq!(r.items.len(), RecentApps::MAX);
        assert_eq!(r.items[0], "app-29");
    }
    #[test]
    fn screen_time_recent_ids_prefers_newest_day_then_usage() {
        let mut s = ScreenTime::default();
        let d = Date::new(2026, 12, 24);
        s.add(d.add(-1), "Old", 500);
        s.add(d.add(-1), "Shared", 900);
        s.add(d, "Low", 60);
        s.add(d, "Shared", 120);
        assert_eq!(s.recent_ids(), ["Shared", "Low", "Old"]);
    }
}
