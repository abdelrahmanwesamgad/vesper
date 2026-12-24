//! settings.json in the data folder. Everything is optional; a missing or broken file means the defaults.
use serde_json::{json, Value};
use std::sync::Mutex;

static NOW: Mutex<Option<Value>> = Mutex::new(None);

fn file() -> std::path::PathBuf {
    crate::os::data_dir().join("settings.json")
}
fn with<T>(f: impl FnOnce(&mut Value) -> T) -> T {
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    f(now.get_or_insert_with(|| std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))))
}
/// Keys: ai, web_address, web_model, web_key, stand_in, by_name, never_ask, look, color, belly, language, speech, hide, shortcut, learned,
/// in_recordings, at_login, auto_update,
/// agents.
pub fn text(key: &str) -> String {
    with(|v| v[key].as_str().unwrap_or("").to_string())
}
pub fn on(key: &str) -> bool {
    with(|v| v[key].as_bool().unwrap_or(false))
}
/// As the file says now, not as it was read before: for a program that runs while the app changes it.
pub fn on_now(key: &str) -> bool {
    std::fs::read(file()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v| v[key].as_bool() == Some(true))
}
pub fn list(key: &str) -> Vec<String> {
    with(|v| v[key].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect())
}
/// Only this user can read the file; on Windows the folder it lies in sees to that.
pub fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    std::io::Write::write_all(&mut open.open(path)?, text.as_bytes())
}
/// Written next to the old file first, so a crash cannot leave half a file.
pub fn set(key: &str, value: Value) {
    with(|v| {
        v[key] = value;
        let (to, temp) = (file(), file().with_extension("tmp"));
        let _ = write_private(&temp, &v.to_string()).and_then(|_| std::fs::rename(&temp, to));
    })
}
