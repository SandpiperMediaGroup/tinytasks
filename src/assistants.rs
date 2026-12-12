//! "Let AI assistants use your tasks". One switch turns AI access on or off for every app (the
//! `tinytasks mcp` server refuses tool calls while it's off), and each AI app found on this
//! computer has its own switch, which adds or removes TinyTasks in that app's MCP settings file.
//! We change only the `tinytasks` entry, keep everything else, leave a `.bak` copy, and refuse a
//! file we can't parse.

use serde::Serialize;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

type Res<T> = Result<T, String>;

const OFF_MESSAGE: &str = "AI access to TinyTasks is turned off. The user can turn it on in TinyTasks Settings › Agents.";

fn access_file() -> PathBuf {
    crate::store::data_dir().join("ai-access")
}

/// Whether AI apps may use the tasks at all, stored as `~/.tinytasks/ai-access`: no file means
/// on (the default), "off" means off. Anything else (a file that can't be read, is empty, cut
/// short or says something else) is an error, and callers treat an error as off: access is
/// never granted because the setting couldn't be read.
pub fn access_state() -> Res<bool> {
    access_state_in(&access_file())
}

fn access_state_in(path: &Path) -> Res<bool> {
    match std::fs::read_to_string(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(format!("TinyTasks can't read its AI access setting ({}: {e}).", path.display())),
        Ok(s) => match s.trim() {
            "off" => Ok(false),
            "on" => Ok(true),
            _ => Err(format!("TinyTasks's AI access setting ({}) is damaged.", path.display())),
        },
    }
}

pub fn access_on() -> bool {
    access_state() == Ok(true)
}

/// Why the MCP server won't run a tool: access is off, or its setting can't be read.
pub fn refusal() -> String {
    match access_state() {
        Ok(_) => OFF_MESSAGE.into(),
        Err(e) => format!("{e} AI access stays off until the user turns it on or off again in TinyTasks Settings › Agents."),
    }
}

#[derive(Clone, Copy)]
enum Format {
    /// A JSON file with servers under this key; `typed` adds `"type": "stdio"` (VS Code).
    Json { key: &'static str, typed: bool },
    /// Codex's `config.toml`, with a `[mcp_servers.tinytasks]` table.
    Toml,
}

struct Target { id: &'static str, name: &'static str, after: &'static str, found: Option<PathBuf>, file: Option<PathBuf>, format: Format }

fn targets() -> Vec<Target> {
    let home = dirs::home_dir();
    let config = dirs::config_dir();
    let h = |p: &str| home.as_ref().map(|d| d.join(p));
    let c = |p: &str| config.as_ref().map(|d| d.join(p));
    let mcp = Format::Json { key: "mcpServers", typed: false };
    vec![
        Target { id: "claude", name: "Claude", after: "Quit and reopen Claude to finish.", found: c("Claude"), file: c("Claude/claude_desktop_config.json"), format: mcp },
        Target { id: "claude-code", name: "Claude Code", after: "New Claude Code sessions will have it.", found: h(".claude"), file: h(".claude.json"), format: mcp },
        Target { id: "codex", name: "Codex", after: "New Codex sessions will have it.", found: h(".codex"), file: h(".codex/config.toml"), format: Format::Toml },
        Target { id: "cursor", name: "Cursor", after: "Cursor picks it up in a moment.", found: h(".cursor"), file: h(".cursor/mcp.json"), format: mcp },
        Target { id: "vscode", name: "VS Code", after: "Start the TinyTasks server from VS Code's MCP list to finish.", found: c("Code/User"), file: c("Code/User/mcp.json"), format: Format::Json { key: "servers", typed: true } },
        Target { id: "windsurf", name: "Windsurf", after: "Refresh MCP servers in Windsurf to finish.", found: h(".codeium/windsurf"), file: h(".codeium/windsurf/mcp_config.json"), format: mcp },
        Target { id: "gemini", name: "Gemini CLI", after: "New Gemini CLI sessions will have it.", found: h(".gemini"), file: h(".gemini/settings.json"), format: mcp },
    ]
}

fn executable() -> Res<String> {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).map_err(|_| "Could not locate the TinyTasks executable.".into())
}

fn read_text(path: &Path) -> Res<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Couldn't read {}: {e}", path.display())),
    }
}

fn unreadable(path: &Path) -> String {
    format!("{} isn't in a format TinyTasks can safely change. Add TinyTasks by hand with the setup below.", path.display())
}

fn read_json(path: &Path) -> Res<Option<Map<String, Value>>> {
    parse_json(path, read_text(path)?.as_deref())
}

fn parse_json(path: &Path, text: Option<&str>) -> Res<Option<Map<String, Value>>> {
    let Some(text) = text else { return Ok(None) };
    if text.trim().is_empty() { return Ok(Some(Map::new())); }
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => Ok(Some(map)),
        _ => Err(unreadable(path)),
    }
}

fn read_toml(path: &Path) -> Res<Option<toml_edit::DocumentMut>> {
    parse_toml(path, read_text(path)?.as_deref())
}

fn parse_toml(path: &Path, text: Option<&str>) -> Res<Option<toml_edit::DocumentMut>> {
    let Some(text) = text else { return Ok(None) };
    text.parse::<toml_edit::DocumentMut>().map(Some).map_err(|_| unreadable(path))
}

/// The command TinyTasks is registered with in this file, if it is.
fn registered(path: &Path, format: Format) -> Option<String> {
    match format {
        Format::Json { key, .. } => {
            let map = read_json(path).ok()??;
            let entry = map.get(key)?.get("tinytasks")?;
            Some(entry.get("command").and_then(Value::as_str).unwrap_or("").to_string())
        }
        Format::Toml => {
            let doc = read_toml(path).ok()??;
            let entry = doc.get("mcp_servers")?.get("tinytasks")?;
            Some(entry.get("command").and_then(|c| c.as_str()).unwrap_or("").to_string())
        }
    }
}

/// "on", "outdated" (points at another copy of TinyTasks) or "off" for one settings file.
fn status_of(path: &Path, format: Format, exe: &str) -> &'static str {
    match registered(path, format) {
        Some(cmd) if cmd == exe => "on",
        Some(_) => "outdated",
        None => "off",
    }
}

/// The app wrote its settings file between TinyTasks reading it and replacing it.
const CHANGED: &str = "changed while TinyTasks was editing it";

/// Replaces a settings file with `text`, made from `original` (the file as it was read, None if
/// it didn't exist). If the file no longer matches `original` (the app saved its own settings
/// meanwhile), nothing is written, so the app's change isn't lost. The version replaced is kept
/// as `<name>.bak`.
fn save(path: &Path, original: Option<&str>, text: String) -> Res<()> {
    if let Some(dir) = path.parent() { std::fs::create_dir_all(dir).map_err(|e| e.to_string())?; }
    if read_text(path)?.as_deref() != original {
        return Err(format!("{} {CHANGED}.", path.display()));
    }
    if let Some(original) = original {
        let mut backup = path.as_os_str().to_owned();
        backup.push(".bak");
        let backup = PathBuf::from(backup);
        let failed = |e: std::io::Error| format!("Couldn't back up {}: {e}", path.display());
        crate::fsutil::replace(&backup, original.as_bytes()).map_err(failed)?;
        // The copy is as private as the settings file it copies.
        #[cfg(unix)]
        std::fs::set_permissions(&backup, std::fs::metadata(path).map_err(failed)?.permissions()).map_err(failed)?;
    }
    crate::fsutil::replace(path, text.as_bytes()).map_err(|e| format!("Couldn't save {}: {e}", path.display()))
}

/// Adds (`Some(exe)`) or removes (`None`) TinyTasks in one settings file, keeping everything else.
/// If the app saves the file at the same moment, TinyTasks reads it again and redoes its change.
fn set_file(path: &Path, format: Format, exe: Option<&str>) -> Res<()> {
    let mut tries = 0;
    loop {
        match set_file_once(path, format, exe) {
            Err(e) if e.contains(CHANGED) && tries < 3 => tries += 1,
            r => return r,
        }
    }
}

fn set_file_once(path: &Path, format: Format, exe: Option<&str>) -> Res<()> {
    let original = read_text(path)?;
    match format {
        Format::Json { key, typed } => {
            let existing = parse_json(path, original.as_deref())?;
            if existing.is_none() && exe.is_none() { return Ok(()); }
            let mut map = existing.clone().unwrap_or_default();
            let servers = map.entry(key).or_insert_with(|| json!({}));
            let Some(servers) = servers.as_object_mut() else { return Err(unreadable(path)) };
            match exe {
                Some(exe) => {
                    let mut entry = json!({ "command": exe, "args": ["mcp"] });
                    if typed { entry["type"] = json!("stdio"); }
                    servers.insert("tinytasks".into(), entry);
                }
                None => { if servers.remove("tinytasks").is_none() { return Ok(()); } }
            }
            save(path, original.as_deref(), serde_json::to_string_pretty(&Value::Object(map)).map_err(|e| e.to_string())? + "\n")
        }
        Format::Toml => {
            let existing = parse_toml(path, original.as_deref())?;
            if existing.is_none() && exe.is_none() { return Ok(()); }
            let mut doc = existing.clone().unwrap_or_default();
            if doc.get("mcp_servers").is_some_and(|s| !s.is_table_like()) { return Err(unreadable(path)); }
            match exe {
                Some(exe) => {
                    if doc.get("mcp_servers").is_none() {
                        let mut t = toml_edit::Table::new();
                        t.set_implicit(true);
                        doc["mcp_servers"] = toml_edit::Item::Table(t);
                    }
                    let mut entry = toml_edit::Table::new();
                    entry["command"] = toml_edit::value(exe);
                    let mut args = toml_edit::Array::new();
                    args.push("mcp");
                    entry["args"] = toml_edit::value(args);
                    doc["mcp_servers"]["tinytasks"] = toml_edit::Item::Table(entry);
                }
                None => {
                    let removed = doc.get_mut("mcp_servers").and_then(|s| s.as_table_like_mut()).and_then(|t| t.remove("tinytasks"));
                    if removed.is_none() { return Ok(()); }
                }
            }
            save(path, original.as_deref(), doc.to_string())
        }
    }
}

#[derive(Serialize)]
pub struct Assistant {
    id: &'static str,
    name: &'static str,
    /// The app seems to be installed (its settings folder exists).
    found: bool,
    /// "on", "outdated" (points at another copy of TinyTasks) or "off".
    status: &'static str,
    /// What to do after turning it on, in a few words.
    after: &'static str,
}

#[derive(Serialize)]
pub struct AiAccess { on: bool, apps: Vec<Assistant>, problem: Option<String> }

#[tauri::command]
pub async fn ai_access() -> Res<AiAccess> {
    let exe = executable()?;
    let apps = targets().into_iter().map(|t| {
        let status = t.file.as_ref().map(|f| status_of(f, t.format, &exe)).unwrap_or("off");
        let found = t.found.as_ref().is_some_and(|d| d.exists()) || status != "off";
        Assistant { id: t.id, name: t.name, found, status, after: t.after }
    }).collect();
    let state = access_state();
    Ok(AiAccess { on: state == Ok(true), apps, problem: state.err() })
}

/// Only Settings and the first-start window change which AI apps can reach TinyTasks.
fn settings_window(window: &tauri::WebviewWindow) -> Res<()> {
    if matches!(window.label(), "settings" | "welcome") { Ok(()) } else { Err("Only Settings can change this.".into()) }
}

// These commands run off the main thread (async), so a slow disk can't stall the windows while
// the switch waits for its answer.
#[tauri::command]
pub async fn set_ai_access(window: tauri::WebviewWindow, on: bool) -> Res<()> {
    settings_window(&window)?;
    set_access_in(&access_file(), on)
}

/// Written whole in one step, so an interrupted write can't leave a cut-off setting behind.
fn set_access_in(path: &Path, on: bool) -> Res<()> {
    crate::fsutil::replace(path, if on { b"on\n" } else { b"off\n" }).map_err(|e| format!("Couldn't save the AI access setting: {e}"))
}

#[tauri::command]
pub async fn set_assistant(window: tauri::WebviewWindow, id: String, on: bool) -> Res<()> {
    settings_window(&window)?;
    let target = targets().into_iter().find(|t| t.id == id).ok_or("Unknown app.")?;
    let file = target.file.ok_or("Couldn't find your home folder.")?;
    let exe = executable()?;
    set_file(&file, target.format, on.then_some(exe.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    const MCP: Format = Format::Json { key: "mcpServers", typed: false };

    fn temp(name: &str, file: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tinytasks-assistants-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(file)
    }
    fn bak(path: &Path) -> PathBuf { PathBuf::from(format!("{}.bak", path.display())) }

    #[test]
    fn ai_access_fails_closed() {
        let path = temp("access", "ai-access");
        assert_eq!(access_state_in(&path), Ok(true), "no setting yet: on");
        set_access_in(&path, false).unwrap();
        assert_eq!(access_state_in(&path), Ok(false));
        set_access_in(&path, true).unwrap();
        assert_eq!(access_state_in(&path), Ok(true));
        for damaged in ["", "of", "OFF please", "\u{0}"] {
            std::fs::write(&path, damaged).unwrap();
            assert!(access_state_in(&path).is_err(), "{damaged:?} must not mean on");
        }
        // Unreadable (here: a folder where the file should be) is off too.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(access_state_in(&path).is_err());
    }

    #[test]
    fn creates_a_missing_file_and_removes_again() {
        let path = temp("missing", "config.json");
        assert_eq!(status_of(&path, MCP, "/x/tinytasks"), "off");
        set_file(&path, MCP, None).unwrap();
        assert!(!path.exists(), "turning off doesn't create a file");
        set_file(&path, MCP, Some("/x/tinytasks")).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["tinytasks"]["args"][0], "mcp");
        assert_eq!(status_of(&path, MCP, "/x/tinytasks"), "on");
        assert!(!bak(&path).exists());
        set_file(&path, MCP, None).unwrap();
        assert_eq!(status_of(&path, MCP, "/x/tinytasks"), "off");
    }

    #[test]
    fn keeps_other_settings_and_backs_up() {
        let path = temp("merge", "config.json");
        let before = r#"{"theme":"dark","mcpServers":{"other":{"command":"o"},"tinytasks":{"command":"/old"}}}"#;
        std::fs::write(&path, before).unwrap();
        assert_eq!(status_of(&path, MCP, "/new"), "outdated");
        set_file(&path, MCP, Some("/new")).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["mcpServers"]["other"]["command"], "o");
        assert_eq!(v["mcpServers"]["tinytasks"]["command"], "/new");
        assert_eq!(std::fs::read_to_string(bak(&path)).unwrap(), before);
    }

    #[test]
    fn vscode_entries_say_stdio() {
        let path = temp("vscode", "mcp.json");
        let f = Format::Json { key: "servers", typed: true };
        set_file(&path, f, Some("/x")).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["servers"]["tinytasks"]["type"], "stdio");
    }

    #[test]
    fn codex_toml_keeps_comments_and_other_servers() {
        let path = temp("codex", "config.toml");
        let before = "# my settings\nmodel = \"o3\"\n\n[mcp_servers.other]\ncommand = \"o\"\n";
        std::fs::write(&path, before).unwrap();
        set_file(&path, Format::Toml, Some("/x/tinytasks")).unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.starts_with("# my settings\nmodel = \"o3\"\n"));
        assert!(after.contains("[mcp_servers.other]\ncommand = \"o\""));
        assert!(after.contains("[mcp_servers.tinytasks]\ncommand = \"/x/tinytasks\"\nargs = [\"mcp\"]"), "{after}");
        assert_eq!(status_of(&path, Format::Toml, "/x/tinytasks"), "on");
        set_file(&path, Format::Toml, None).unwrap();
        assert_eq!(status_of(&path, Format::Toml, "/x/tinytasks"), "off");
        assert!(std::fs::read_to_string(&path).unwrap().contains("[mcp_servers.other]"));
    }

    #[test]
    fn refuses_a_file_it_cannot_read() {
        let path = temp("bad", "config.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert!(set_file(&path, MCP, Some("/x")).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        std::fs::write(&path, r#"{"mcpServers":[1]}"#).unwrap();
        assert!(set_file(&path, MCP, Some("/x")).is_err());
        let toml = temp("badtoml", "config.toml");
        std::fs::write(&toml, "this is = = not toml").unwrap();
        assert!(set_file(&toml, Format::Toml, Some("/x")).is_err());
    }

    #[test]
    fn an_app_saving_its_settings_meanwhile_is_not_overwritten() {
        let dir = std::env::temp_dir().join(format!("tinytasks-assist-race-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        std::fs::write(&path, "{\"theme\":\"dark\"}").unwrap();
        // TinyTasks read one version; the app wrote another before TinyTasks saved.
        let read_by_us = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, "{\"theme\":\"light\",\"new\":1}").unwrap();
        assert!(save(&path, Some(&read_by_us), "{}".into()).unwrap_err().contains(CHANGED));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"theme\":\"light\",\"new\":1}");
        // set_file reads again and keeps the app's change.
        set_file(&path, MCP, Some("/x/tinytasks")).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"new\": 1") && text.contains("/x/tinytasks"), "{text}");
        std::fs::remove_dir_all(dir).unwrap();
    }
}