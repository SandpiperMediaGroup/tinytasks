//! The task list is a markdown file: `~/.tinytasks/tasks.md` unless the user picks another
//! (one in a Google Drive folder, say, so agents anywhere can read it). The app and every
//! agent's MCP server read it, change it and write it back whole, under a lock. Lines
//! TinyTasks doesn't understand, and tasks nobody touched, are written back exactly as they were.
//!
//! ```markdown
//! - [ ] Renew the domain @added(2026-11-04 09:12) @id(15)
//!
//! ## Stripe billing setup
//!
//! - [ ] Add the STRIPE_KEY secret in Vercel @priority(1) @due(2026-11-06) @mydesk(2026-11-04) @from(claude-code) @added(2026-11-04 10:12) @id(7)
//!   Details go on indented lines under the task.
//! ```

use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize)]
pub struct Task {
    pub id: i64,
    pub uid: Option<String>,
    pub title: String,
    pub details: String,
    /// The agent harness, as its MCP client reports itself (e.g. "claude-code"). Empty: the user.
    pub agent: String,
    /// The conversation the task came from: the `## heading` it sits under.
    pub chat: String,
    pub link: String,
    pub created_at: i64,
    pub done_at: Option<i64>,
    /// 0 (most urgent) to 3, or none.
    pub priority: Option<i64>,
    /// `YYYY-MM-DD`.
    pub due: Option<String>,
    /// On the user's desk: what they're focusing on today. The desk clears overnight.
    pub mydesk: bool,
    /// Sticky note color, `@color(purple)`: one of [`COLORS`]. None: the theme's (or the list's tint).
    pub color: Option<String>,
    /// One level of subtasks; each child remains a full task with its own ID and details.
    pub parent_id: Option<i64>,
    pub position: i64,
    pub manual_order: Option<i64>,
    pub ordered: bool,
}

pub fn valid_priority(p: i64) -> bool {
    (0..=3).contains(&p)
}

/// Sticky note colors a task can have.
pub const COLORS: [&str; 6] = ["yellow", "green", "pink", "purple", "blue", "gray"];

pub fn valid_color(c: &str) -> bool {
    COLORS.contains(&c)
}

pub fn valid_due(d: &str) -> bool {
    NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok()
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// `~/.tinytasks`: settings, the lock and per-machine state. Deliberately not AppData: on
/// Windows, Store apps (Claude, Codex, ...) and everything they launch get a private,
/// redirected AppData, so each agent would see a different one. The home folder isn't redirected.
pub fn data_dir() -> PathBuf {
    let dir = std::env::var_os("TINYTASKS_DATA_DIR").map(PathBuf::from)
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(std::env::temp_dir).join(".tinytasks"));
    let _ = fs::create_dir_all(&dir);
    dir
}

fn setting_file() -> PathBuf {
    data_dir().join("file")
}

/// Where the list lives, and whether the user chose that folder (rather than the default).
/// Only a missing setting means the default list. A setting that can't be read, or is empty or
/// not a full path, is an error: falling back to the default would quietly start a second list
/// while the real one sits in the chosen folder.
pub fn location() -> Result<(PathBuf, bool), String> {
    if let Ok(p) = std::env::var("TINYTASKS_FILE") {
        return Ok((PathBuf::from(p), false));
    }
    location_from(&setting_file())
}

fn location_from(setting: &Path) -> Result<(PathBuf, bool), String> {
    let broken = || format!(
        "The setting for where your tasks are kept ({}) can't be read. Choose the folder again in TinyTasks.",
        setting.display());
    match fs::read_to_string(setting) {
        Ok(s) => {
            let p = PathBuf::from(s.trim());
            if s.trim().is_empty() || !p.is_absolute() { return Err(broken()); }
            Ok((p, true))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((data_dir().join("tasks.md"), false)),
        Err(_) => Err(broken()),
    }
}

pub fn path() -> Result<PathBuf, String> {
    Ok(location()?.0)
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

fn open_count_in(text: &str) -> usize {
    parse(text).open_count()
}

/// Keep the list in `tasks.md` in another folder (say, one Google Drive syncs). If that folder
/// has no list yet, yours moves there (the old file stays put, as a backup). If it already has
/// one, from another computer say, TinyTasks switches to it; lists are never merged.
/// Returns a sentence saying which happened.
pub fn use_folder(dir: &Path) -> Result<String, String> {
    let _lock = lock()?;
    // A stuck archive move keeps its own record (with full paths), so it doesn't stop moving
    // the list: the move can still be finished or set aside afterwards.
    let _ = recover_archive(&data_dir().join("archive-pending.json"));
    let (old, chosen) = location()?;
    use_folder_in(&old, chosen, dir, &setting_file())
}

fn use_folder_in(old: &Path, chosen: bool, dir: &Path, setting: &Path) -> Result<String, String> {
    let new = dir.join("tasks.md");
    if same_file(old, &new) {
        return Ok("Your tasks are already kept there.".into());
    }
    let existing = read(&new)?;
    // The current list, or why it can't be read. An unreadable list is never taken for an empty
    // one: that would start a separate list and leave the real one behind without saying so.
    let current = read_list(old, chosen);
    let msg = if has_list(&existing) {
        let theirs = open_count_in(&existing);
        let mut m = format!("Using the list already in that folder ({theirs} open).");
        match &current {
            Ok(text) => {
                let ours = open_count_in(text);
                if ours > 0 { m += &format!(" The {ours} open tasks you had stay in the old file."); }
            }
            Err(_) => m += &format!(" Your old list at {} couldn't be read, so it stays there as it was.", old.display()),
        }
        m
    } else {
        let current = match current {
            Ok(text) => text,
            // The user made an empty tasks.md there on purpose: start using it, and say so.
            Err(_) if new.exists() && existing.trim().is_empty() => {
                let msg = format!("Using the empty list in that folder. Your old list at {} couldn't be read, so it stays there as it was.", old.display());
                write(&new, &format!("{HEADER}\n"))?;
                save_setting(setting, &new)?;
                return Ok(msg);
            }
            Err(e) => return Err(format!(
                "{e} TinyTasks didn't switch folders, so nothing was lost. Once the old list can be read, \
                 try again to move it. To start a new, empty list there instead, put an empty file \
                 named tasks.md in that folder and choose it again."
            )),
        };
        // A file holding only the header (or nothing) is empty. Anything else here has no list
        // structure (has_list said so), so it is kept above the moved list.
        let existing = if existing.trim() == HEADER.trim() { String::new() } else { existing };
        let mut text = match (existing.trim().is_empty(), current.trim().is_empty()) {
            (true, _) => current,
            (false, true) => existing,
            (false, false) => format!("{}\n\n{}", existing.trim_end(), current),
        };
        if text.trim().is_empty() {
            // Create the file now, so a missing file later means something's wrong.
            text = format!("{HEADER}\n");
        }
        write(&new, &text)?;
        match parse(&text).tasks().count() {
            0 => "Your tasks will be kept there.".to_string(),
            n => format!("Moved your {n} tasks there. The old file stays where it was, as a backup."),
        }
    };
    save_setting(setting, &new)?;
    Ok(msg)
}

/// Whether a task file is a list already in use, even one with no tasks right now: it has
/// tasks, named lists, agent metadata (store identity, questions, request receipts) or the
/// last-id mark. Such a file is used as it is, never joined to another one.
fn has_list(text: &str) -> bool {
    let list = parse(text);
    list.tasks().next().is_some()
        || !list.chats().iter().all(|c| c.is_empty())
        || text.contains("<!-- tinytasks-agent-state ")
        || text.contains(ID_MARK)
}

/// Where the list is, written whole in one step so an interrupted write can't leave it cut off.
fn save_setting(setting: &Path, list: &Path) -> Result<(), String> {
    crate::fsutil::replace(setting, list.to_string_lossy().as_bytes()).map_err(|e| write_error(e, setting))
}

// ---- reading and writing ----

/// The list file's text. The default file may not exist yet (it's created on the first task),
/// but one in a folder the user chose always does: if it's gone, the drive or sync app is
/// probably offline, and starting a fresh file would fork the list.
fn read_list(p: &Path, chosen: bool) -> Result<String, String> {
    if chosen && !p.exists() {
        return Err(format!(
            "Can't find the task list at {}. If that folder is synced (Google Drive, Dropbox, ...), \
             check that the sync app is running, or choose another folder in TinyTasks.",
            p.display()
        ));
    }
    read(p)
}

/// The list as it is now (no lock: writes replace the file in one step). A stuck archive move
/// doesn't stop reading: the active file is always whole (each write replaces it in one step).
pub fn load() -> Result<List, String> {
    let journal = data_dir().join("archive-pending.json");
    if journal.exists() {
        let _lock = lock()?;
        let _ = recover_archive(&journal);
    }
    let (p, chosen) = location()?;
    Ok(parse_cached(&read_list(&p, chosen)?))
}

/// The last file read and parsed for the window. A refresh asks for the tasks, lists, desk and
/// questions separately; while the file's text is the same, it's parsed once, not each time.
static PARSED: std::sync::Mutex<Option<List>> = std::sync::Mutex::new(None);

fn parse_cached(text: &str) -> List {
    if let Ok(c) = PARSED.lock() {
        if let Some(list) = c.as_ref().filter(|l| l.original == text) { return list.clone(); }
    }
    let list = parse(text);
    if let Ok(mut c) = PARSED.lock() { *c = Some(list.clone()); }
    list
}

/// Read, change and write back the list, holding the lock so two writers can't interleave.
/// Writes only if something changed (including ids and dates stamped onto hand-typed tasks).
pub fn change<R>(f: impl FnOnce(&mut List) -> Result<R, String>) -> Result<R, String> {
    let _lock = lock()?;
    recover_archive(&data_dir().join("archive-pending.json"))?;
    let (p, chosen) = location()?;
    let text = read_list(&p, chosen)?;
    let mut list = parse(&text);
    let r = f(&mut list)?;
    crate::questions::reconcile(&mut list)?;
    let out = list.render();
    if out != text {
        write(&p, &out)?;
    }
    Ok(r)
}

// Work on the original text when managing whole sections, so notes, unknown attributes,
// completed tasks, sibling order, and line endings survive an archive or rename unchanged.
struct Section {
    name: String,
    start: usize,
    body: usize,
    end: usize,
}

fn sections(text: &str) -> Vec<Section> {
    let lines = split_lines(text);
    // Byte offset of each line, so sections can be cut from the original text.
    let mut offsets = Vec::with_capacity(lines.len() + 1);
    let mut offset = 0;
    for raw in text.split_inclusive('\n') {
        offsets.push(offset);
        offset += raw.len();
    }
    offsets.push(text.len());
    let mut result: Vec<Section> = Vec::new();
    for (i, piece) in pieces(&lines) {
        match piece {
            Piece::Text => {
                if let Some(name) = heading(lines[i]) {
                    if let Some(previous) = result.last_mut() { previous.end = offsets[i]; }
                    result.push(Section { name, start: offsets[i], body: offsets[i + 1], end: text.len() });
                }
            }
            Piece::Task { .. } if result.is_empty() => {
                result.push(Section { name: String::new(), start: offsets[i], body: offsets[i], end: text.len() });
            }
            _ => {}
        }
    }
    result
}

/// The lines of the file without their line endings (and without an empty line after the last
/// newline), one for each piece `split_inclusive('\n')` gives.
fn split_lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    if lines.last() == Some(&"") {
        lines.pop(); // the file's final newline
    }
    lines
}

/// How a line is read.
enum Piece<'a> {
    /// Inside a `<!-- comment -->` or a ``` fence, or a line with a comment in it: never a task
    /// or a list heading (the header shows examples of both).
    Hidden,
    /// Any other line that isn't a task, list headings included.
    Text,
    /// A task line and the indented lines under it (its details), up to line `end`.
    Task { done: bool, rest: &'a str, end: usize },
}

/// The one reading of the file's structure. The window's tasks and the raw sections that renaming,
/// archiving and deleting a list cut out both come from here, so they can't disagree: a fence
/// or comment in a task's details is part of the details, not the start of hidden text that
/// could swallow the next list.
fn pieces<'a>(lines: &[&'a str]) -> Vec<(usize, Piece<'a>)> {
    let mut out = Vec::new();
    let (mut comment, mut fence) = (false, false);
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let hidden = comment || fence || line.contains("<!--");
        if !comment && line.trim_start().starts_with("```") { fence = !fence; }
        if !fence {
            if let Some(open) = line.rfind("<!--") { comment = !line[open..].contains("-->"); }
            else if line.contains("-->") { comment = false; }
        }
        if hidden {
            out.push((i, Piece::Hidden));
            i += 1;
            continue;
        }
        let Some((done, rest)) = checkbox(line) else {
            out.push((i, Piece::Text));
            i += 1;
            continue;
        };
        // The body: indented lines below, blank lines included when more indented ones follow.
        let mut end = i + 1;
        let mut j = i + 1;
        while j < lines.len() {
            let l = lines[j];
            if l.trim().is_empty() {
                j += 1;
            } else if l.starts_with(' ') || l.starts_with('\t') {
                j += 1;
                end = j;
            } else {
                break;
            }
        }
        out.push((i, Piece::Task { done, rest, end }));
        i = end;
    }
    out
}

fn valid_chat_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.chars().count() > 200 || name.contains(['\r', '\n']) || name.ends_with('#') {
        return Err("Use a list name of 1–200 characters on one line, without a trailing #.".into());
    }
    Ok(())
}

fn split_chat(text: &str, name: &str) -> Result<(String, String), String> {
    if !sections(text).iter().any(|s| s.name == name) { return Err("That list is gone. Refresh and try again.".into()); }
    let (remaining, mut removed) = cut_sections(text, |n| n == name)?;
    if name.is_empty() {
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        removed = format!("## Personal{newline}{newline}{removed}");
    }
    Ok((remaining, removed))
}

/// Cuts the sections whose names `pick` chooses out of the text: (what stays, what was cut).
/// Before anything is deleted or archived, checks that the cut holds exactly the tasks the
/// window shows in those lists, and what stays holds every other task. If the file is put
/// together in a way where that isn't so, nothing is cut.
fn cut_sections(text: &str, pick: impl Fn(&str) -> bool) -> Result<(String, String), String> {
    let (mut remaining, mut removed, mut offset) = (String::new(), String::new(), 0);
    for section in sections(text).into_iter().filter(|s| pick(&s.name)) {
        remaining.push_str(&text[offset..section.start]);
        removed.push_str(&text[section.start..section.end]);
        offset = section.end;
    }
    remaining.push_str(&text[offset..]);
    let lines = |t: &str| -> Vec<String> { parse(t).tasks().map(|t| t.title.clone() + &t.details).collect() };
    let all = parse(text);
    let picked: Vec<String> = all.tasks().filter(|t| pick(&t.chat)).map(|t| t.title.clone() + &t.details).collect();
    let kept: Vec<String> = all.tasks().filter(|t| !pick(&t.chat)).map(|t| t.title.clone() + &t.details).collect();
    if lines(&removed) != picked || lines(&remaining) != kept {
        return Err("TinyTasks can't safely tell where this list ends in the task file, so nothing was changed. \
                    Open the file and look for an unfinished ``` code block or <!-- comment near this list.".into());
    }
    Ok((remaining, removed))
}

fn rename_chat_text(text: &str, name: &str, new_name: &str) -> Result<String, String> {
    valid_chat_name(new_name)?;
    let sections = sections(text);
    if !sections.iter().any(|s| s.name == name) { return Err("That list is gone. Refresh and try again.".into()); }
    if sections.iter().any(|s| s.name != name && s.name.eq_ignore_ascii_case(new_name)) {
        return Err("A list with that name already exists.".into());
    }
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let (mut out, mut offset) = (String::new(), 0);
    for section in sections.into_iter().filter(|s| s.name == name) {
        out.push_str(&text[offset..section.start]);
        out.push_str(&format!("{}{newline}", heading_line(new_name)));
        offset = section.body;
    }
    out.push_str(&text[offset..]);
    Ok(out)
}

pub fn rename_chat(name: &str, new_name: &str) -> Result<(), String> {
    let _lock = lock()?;
    recover_archive(&data_dir().join("archive-pending.json"))?;
    let (p, chosen) = location()?;
    let text = read_list(&p, chosen)?;
    write(&p, &rename_chat_text(&text, name, new_name.trim())?)
}

pub fn delete_chat(name: &str) -> Result<(), String> {
    let _lock = lock()?;
    recover_archive(&data_dir().join("archive-pending.json"))?;
    let (p, chosen) = location()?;
    let text = read_list(&p, chosen)?;
    let after = reconcile_removed(&keep_id_mark_text(&text, split_chat(&text, name)?.0))?;
    write(&p, &forget_removed(&text, &after)?)
}

/// After cutting tasks out of the file (deleting a list), drops what the agent metadata still
/// says about them, changing only the metadata line.
fn forget_removed(before: &str, after: &str) -> Result<String, String> {
    let kept: std::collections::HashSet<String> = parse(after).tasks().filter_map(|t| t.uid.clone()).collect();
    let gone: Vec<String> = parse(before).tasks().filter_map(|t| t.uid.clone()).filter(|u| !kept.contains(u)).collect();
    let list = parse(after);
    let Ok(mut state) = crate::agent_state::load(&list) else { return Ok(after.into()) };
    if !crate::agent_state::forget_tasks(&mut state, &gone) { return Ok(after.into()); }
    let mut list = list;
    crate::agent_state::save(&mut list, &state)?;
    let Some(meta) = list.agent_metadata()?.map(String::from) else { return Ok(after.into()) };
    Ok(with_metadata_line(after, &meta))
}

fn with_metadata_line(text: &str, meta: &str) -> String {
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        if line.starts_with("<!-- tinytasks-agent-state ") {
            out.push_str(&format!("<!-- tinytasks-agent-state {meta} -->{}", if line.ends_with("\r\n") { "\r\n" } else { "\n" }));
        } else { out.push_str(line); }
    }
    out
}

#[derive(Deserialize, Serialize)]
struct ArchiveMove {
    active: PathBuf,
    archive: PathBuf,
    active_before: String,
    active_after: String,
    archive_before: String,
    archive_after: String,
}

// Retain a local journal until both atomic file replacements finish. After an interruption,
// finish the same move; never append a second copy or remove tasks that weren't saved first.
fn recover_archive(journal: &Path) -> Result<(), String> {
    if !journal.exists() { return Ok(()); }
    let pending: ArchiveMove = serde_json::from_str(&read(journal)?).map_err(|e| format!("Can't read the pending archive move: {e}"))?;
    let active = read(&pending.active)?;
    let archived = read(&pending.archive)?;
    if (active != pending.active_before && active != pending.active_after)
        || (archived != pending.archive_before && archived != pending.archive_after) {
        return Err("An interrupted archive move needs attention: tasks.md or archive.md changed before it finished. Your tasks and the recovery copy are preserved in archive-pending.json in the TinyTasks settings folder.".into());
    }
    if archived != pending.archive_after { write(&pending.archive, &pending.archive_after)?; }
    if active != pending.active_after { write(&pending.active, &pending.active_after)?; }
    fs::remove_file(journal).map_err(|e| write_error(e, journal))
}

/// An archive move that couldn't finish, if there is one: what stopped it.
pub fn archive_problem() -> Option<String> {
    let journal = data_dir().join("archive-pending.json");
    if !journal.exists() { return None; }
    let _lock = lock().ok()?;
    recover_archive(&journal).err()
}

/// Sets aside an archive move that can't finish, so TinyTasks can change the list again.
/// Nothing is lost: if archive.md never got the list, tasks.md gets it back (when tasks.md was
/// already cut and hasn't changed since); the record of the move is kept beside it as
/// `archive-pending-<time>.json`, with both files' text from before and after.
pub fn set_aside_archive() -> Result<String, String> {
    let _lock = lock()?;
    set_aside_archive_at(&data_dir().join("archive-pending.json"))
}

fn set_aside_archive_at(journal: &Path) -> Result<String, String> {
    if !journal.exists() { return Ok("There's no unfinished archive.".into()); }
    if recover_archive(journal).is_ok() { return Ok("The archive finished.".into()); }
    let kept = journal.with_file_name(format!("archive-pending-{}.json", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    let raw = read(journal)?;
    let msg = match serde_json::from_str::<ArchiveMove>(&raw) {
        Ok(m) => {
            let active = read(&m.active)?;
            let archived = read(&m.archive)?;
            if archived == m.archive_before && active == m.active_after {
                // tasks.md lost the list but archive.md never got it: put it back.
                write(&m.active, &m.active_before)?;
                "The list wasn't archived, so it's back in your tasks.".to_string()
            } else {
                format!("The unfinished archive was set aside. Its copy of your tasks is in {}.", kept.display())
            }
        }
        Err(_) => format!("The unfinished archive was set aside. Its record is in {}.", kept.display()),
    };
    fs::rename(journal, &kept).map_err(|e| write_error(e, journal))?;
    Ok(msg)
}

fn archive_chat_files(active: &Path, archive: &Path, journal: &Path, text: &str, name: &str) -> Result<(), String> {
    let (active_after, removed) = split_chat(text, name)?;
    let active_after = reconcile_removed(&keep_id_mark_text(text, active_after))?;
    let archive_before = read(archive)?;
    let mut archive_after = archive_before.clone();
    if !archive_after.is_empty() {
        if !archive_after.ends_with('\n') { archive_after.push('\n'); }
        archive_after.push('\n');
    }
    archive_after.push_str(&removed);
    archive_after = archive_sources(text, &removed, &archive_after)?;
    let pending = ArchiveMove { active: active.into(), archive: archive.into(), active_before: text.into(), active_after, archive_before, archive_after };
    write(journal, &serde_json::to_string(&pending).map_err(|e| e.to_string())?)?;
    recover_archive(journal)
}

pub fn archive_chat(name: &str) -> Result<PathBuf, String> {
    let _lock = lock()?;
    let journal = data_dir().join("archive-pending.json");
    recover_archive(&journal)?;
    let (p, chosen) = location()?;
    let text = read_list(&p, chosen)?;
    let p = if p.is_absolute() { p } else { std::env::current_dir().map_err(|e| e.to_string())?.join(p) };
    let archive = p.with_file_name("archive.md");
    if same_file(&p, &archive) { return Err("The active task file must be separate from archive.md.".into()); }
    archive_chat_files(&p, &archive, &journal, &text, name)?;
    Ok(archive)
}

/// Writers on this machine take turns through a lock file next to the settings (not next to
/// the list, so it never syncs). Released when the returned file is dropped.
fn lock() -> Result<fs::File, String> {
    let p = data_dir().join("tasks.lock");
    let f = OpenOptions::new().create(true).truncate(false).write(true).open(&p).map_err(|e| write_error(e, &p))?;
    f.lock().map_err(|e| write_error(e, &p))?;
    Ok(f)
}

fn read(p: &Path) -> Result<String, String> {
    match fs::read_to_string(p) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("Can't read {}: {e}", p.display())),
    }
}

/// Write to a temporary file and swap it in, so nobody (Drive sync included) sees half a file.
/// If replacement fails, retain the prior file and report the error; never truncate it in place.
fn write(p: &Path, text: &str) -> Result<(), String> {
    crate::fsutil::replace(p, text.as_bytes()).map_err(|e| write_error(e, p))
}

fn write_error(e: std::io::Error, p: &Path) -> String {
    if matches!(e.kind(), ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem) {
        format!(
            "TinyTasks can read but not save here: this process isn't allowed to write {}. That usually \
             means it was started from a sandboxed shell instead of as an MCP server. Use the tinytasks \
             MCP tools (if this chat started before TinyTasks was set up, the user needs to start a new \
             chat), or ask the user to add the task themselves.",
            p.display()
        )
    } else {
        format!("Can't save {}: {e}", p.display())
    }
}

// ---- the file format ----

/// Shown to anyone (any agent) who opens the raw file; markdown viewers hide it.
const HEADER: &str = "<!-- TinyTasks: the user's to-do list. You may edit this file directly.
- [ ] is an open task, - [x] a done one. A \"## Heading\" is a task list.
Read all existing lists and tasks before adding anything; update or reuse a matching task first.
Reuse an existing list, or Personal (no heading), unless a new continuing home is clearly needed.
Conversation origin is attribution, not a reason to create a list. Preserve @uid and agent metadata.
Use priority sparingly: omit it by default; set it only for clear urgency or an explicit user request.
@priority(0-3): 0 is most urgent. @due(YYYY-MM-DD). @mydesk(YYYY-MM-DD): on the user's desk (their focus) that day only;
write @mydesk(today) and TinyTasks fills in the date.
@from(agent): who added it. @link(url): back to that chat. @added/@done(YYYY-MM-DD HH:MM).
@id(n): unique, never change it. TinyTasks fills in @id and @added when you leave them out.
Use subtasks for related steps toward one outcome; keep independent actions separate.
Use numbered steps when sequence matters and a checklist otherwise.
@parent(id) and @position(0-based): a subtask and its sibling order. Keep these as top-level task lines.
@subtasks(ordered): show a parent's subtasks as numbered steps. One level of subtasks is supported.
Details go on lines indented two spaces under the task. Leave everything else as it is. -->";

const PREVIOUS_HEADER: &str = "<!-- TinyTasks: the user's to-do list. You may edit this file directly.
- [ ] is an open task, - [x] a done one. A \"## Heading\" is the chat the tasks under it came from.
Use the actual originating conversation title as its ## Heading whenever available; reuse it consistently.
If unavailable, use a concise descriptive fallback.
Use priority sparingly: omit it by default; set it only for clear urgency or an explicit user request.
@priority(0-3): 0 is most urgent. @due(YYYY-MM-DD). @mydesk(YYYY-MM-DD): on the user's desk (their focus) that day only;
write @mydesk(today) and TinyTasks fills in the date.
@from(agent): who added it. @link(url): back to that chat. @added/@done(YYYY-MM-DD HH:MM).
@id(n): unique, never change it. TinyTasks fills in @id and @added when you leave them out.
Use subtasks for related steps toward one outcome; keep independent actions separate.
Use numbered steps when sequence matters and a checklist otherwise.
@parent(id) and @position(0-based): a subtask and its sibling order. Keep these as top-level task lines.
@subtasks(ordered): show a parent's subtasks as numbered steps. One level of subtasks is supported.
Details go on lines indented two spaces under the task. Leave everything else as it is. -->";

// Only upgrade our exact prior header; preserve any user-customized guidance.
const LEGACY_HEADER: &str = "<!-- TinyTasks: the user's to-do list. You may edit this file directly.
- [ ] is an open task, - [x] a done one. A \"## Heading\" is the chat the tasks under it came from.
@priority(0-3): 0 is most urgent. @due(YYYY-MM-DD). @mydesk(YYYY-MM-DD): on the user's desk (their focus) that day only;
write @mydesk(today) and TinyTasks fills in the date.
@from(agent): who added it. @link(url): back to that chat. @added/@done(YYYY-MM-DD HH:MM).
@id(n): unique, never change it. TinyTasks fills in @id and @added when you leave them out.
@parent(id) and @position(0-based): a subtask and its sibling order. Keep these as top-level task lines.
@subtasks(ordered): show a parent's subtasks as numbered steps. One level of subtasks is supported.
Details go on lines indented two spaces under the task. Leave everything else as it is. -->";

/// Ids are never reused. New tasks get the highest id plus one, so when the task holding the
/// highest id is deleted, archived or moved away, this hidden line remembers it. Otherwise a
/// sticky note, agent or second computer still holding the old id could change the new task.
const ID_MARK: &str = "<!-- tinytasks-last-id ";

/// `after` (what's left of `before` once tasks were taken out as text), remembering the highest
/// id `before` had given out. Everything else is kept byte for byte.
fn keep_id_mark_text(before: &str, after: String) -> String {
    let top = parse(before).max_id();
    if parse(&after).max_id() >= top { return after; }
    let newline = if before.contains("\r\n") { "\r\n" } else { "\n" };
    let line = format!("{ID_MARK}{top} -->{newline}");
    let mut found = false;
    let out: String = after.split_inclusive('\n').map(|l| if l.starts_with(ID_MARK) { found = true; line.as_str() } else { l }).collect();
    if found { out } else { line + &after }
}

#[derive(Clone)]
pub struct List {
    blocks: Vec<Block>,
    crlf: bool,
    pub original: String,
}

#[derive(Clone)]
enum Block {
    Text(String),
    Task(Entry),
}

#[derive(Clone)]
struct Entry {
    task: Task,
    /// Attributes and #tags TinyTasks doesn't use, kept in the order they were written.
    extras: Vec<String>,
    /// The task's lines as read; `None` once changed, so it's written out fresh.
    raw: Option<Vec<String>>,
    /// The day it was put on the desk (`today` until filled in). Only today's count.
    desk: Option<String>,
}

/// Today's date, `YYYY-MM-DD`, local time.
pub fn today() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub struct NewTask<'a> {
    pub title: &'a str,
    pub details: &'a str,
    pub agent: &'a str,
    pub chat: &'a str,
    pub link: &'a str,
    pub priority: Option<i64>,
    pub due: Option<&'a str>,
    pub mydesk: bool,
}

/// What to change on a task; `None` leaves a field as it is.
#[derive(Default)]
pub struct Changes<'a> {
    pub title: Option<&'a str>,
    pub agent: Option<&'a str>,
    pub details: Option<&'a str>,
    pub link: Option<&'a str>,
    pub chat: Option<&'a str>,
    /// `Some(None)` clears it.
    pub priority: Option<Option<i64>>,
    pub due: Option<Option<&'a str>>,
    pub mydesk: Option<bool>,
    pub color: Option<Option<&'a str>>,
}

fn heading(line: &str) -> Option<String> {
    line.strip_prefix("## ").map(|h| h.trim().trim_end_matches('#').trim().replace("<\\!--", "<!--"))
}

/// A list's `## heading` line. A comment opener in the name is escaped, or it would hide the line.
fn heading_line(name: &str) -> String {
    format!("## {}", name.replace("<!--", "<\\!--"))
}

fn is_blank(b: &Block) -> bool {
    matches!(b, Block::Text(t) if t.trim().is_empty())
}

fn is_heading(b: &Block) -> bool {
    matches!(b, Block::Text(t) if heading(t).is_some())
}

fn checkbox(line: &str) -> Option<(bool, &str)> {
    for (prefix, done) in [("- [ ] ", false), ("- [x] ", true), ("- [X] ", true), ("* [ ] ", false), ("* [x] ", true), ("* [X] ", true)] {
        if let Some(rest) = line.strip_prefix(prefix) {
            return Some((done, rest));
        }
    }
    None
}

pub fn parse(text: &str) -> List {
    let crlf = text.contains("\r\n");
    let lines = split_lines(text);
    let mut blocks = Vec::new();
    let mut chat = String::new();
    for (i, piece) in pieces(&lines) {
        let line = lines[i];
        match piece {
            Piece::Hidden => blocks.push(Block::Text(line.to_string())),
            Piece::Text => {
                if let Some(h) = heading(line) { chat = h; }
                blocks.push(Block::Text(line.to_string()));
            }
            Piece::Task { done, rest, end } => {
                let details = lines[i + 1..end]
                    .iter()
                    .map(|l| {
                        if l.trim().is_empty() {
                            ""
                        } else {
                            l.strip_prefix("  ").or_else(|| l.strip_prefix('\t')).or_else(|| l.strip_prefix(' ')).unwrap_or(l)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                let mut entry = parse_task(rest, done, &chat);
                entry.task.details = details;
                entry.raw = Some(lines[i..end].iter().map(|l| l.to_string()).collect());
                blocks.push(Block::Task(entry));
            }
        }
    }
    let mut list = List { blocks, crlf, original: text.to_string() };
    list.fill_in();
    list
}

/// Splits a task line into its title and its `@name(value)` attributes and `#tags`.
fn parse_task(rest: &str, done: bool, chat: &str) -> Entry {
    let mut task = Task {
        id: 0,
        uid: None,
        title: String::new(),
        details: String::new(),
        agent: String::new(),
        chat: chat.to_string(),
        link: String::new(),
        created_at: 0,
        done_at: None,
        priority: None,
        due: None,
        mydesk: false,
        color: None,
        parent_id: None,
        position: 0,
        manual_order: None,
        ordered: false,
    };
    let mut extras = Vec::new();
    let mut title = String::new();
    let mut done_stamp = None;
    let mut desk = None;
    let chars: Vec<(usize, char)> = rest.char_indices().collect();
    let mut k = 0;
    while k < chars.len() {
        let (pos, c) = chars[k];
        let at_word_start = k == 0 || chars[k - 1].1.is_whitespace();
        // An escaped character is part of the title (see `escape_title`).
        if c == '\\' && chars.get(k + 1).is_some_and(|n| ESCAPED.contains(&n.1)) {
            title.push(chars[k + 1].1);
            k += 2;
            continue;
        }
        if at_word_start && c == '@' {
            let mut n = k + 1;
            while n < chars.len() && (chars[n].1.is_ascii_alphanumeric() || chars[n].1 == '-' || chars[n].1 == '_') {
                n += 1;
            }
            let name = &rest[chars[k].0 + 1..chars.get(n).map_or(rest.len(), |c| c.0)];
            if !name.is_empty() && n < chars.len() && chars[n].1 == '(' {
                // Find the matching ")" so values like links can contain parentheses.
                let mut depth = 0;
                let mut close = None;
                for (m, &(_, ch)) in chars.iter().enumerate().skip(n) {
                    match ch {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                close = Some(m);
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(close) = close {
                    let value = rest[chars[n].0 + 1..chars[close].0].trim();
                    let raw = &rest[pos..chars[close].0 + 1];
                    match name {
                        "id" => task.id = value.parse().unwrap_or(0),
                        "uid" => task.uid = Some(value.to_string()),
                        "parent" if value.parse::<i64>().is_ok_and(|v| v > 0) => task.parent_id = value.parse().ok(),
                        "position" if value.parse::<i64>().is_ok_and(|v| v >= 0) => task.position = value.parse().unwrap_or(0),
                        "order" if value.parse::<i64>().is_ok_and(|v| v >= 0) => task.manual_order = value.parse().ok(),
                        "subtasks" if value == "ordered" => task.ordered = true,
                        "priority" => task.priority = value.parse().ok().filter(|p| valid_priority(*p)),
                        "due" if valid_due(value) => task.due = Some(value.to_string()),
                        "color" if valid_color(value) => task.color = Some(value.to_string()),
                        "mydesk" => desk = Some(if valid_due(value) { value.to_string() } else { "today".to_string() }),
                        "from" => task.agent = value.to_string(),
                        "link" => task.link = value.replace("%28", "(").replace("%29", ")").replace("%3C!--", "<!--"),
                        "added" => task.created_at = parse_time(value).unwrap_or(0),
                        "done" => done_stamp = parse_time(value),
                        _ => extras.push(raw.to_string()),
                    }
                    k = close + 1;
                    continue;
                }
            } else if name == "mydesk" {
                desk = Some("today".to_string());
                k = n;
                continue;
            }
        } else if at_word_start && c == '#' && chars.get(k + 1).is_some_and(|c| c.1.is_alphabetic()) {
            let mut n = k + 1;
            while n < chars.len() && !chars[n].1.is_whitespace() {
                n += 1;
            }
            extras.push(rest[pos..chars.get(n).map_or(rest.len(), |c| c.0)].to_string());
            k = n;
            continue;
        }
        title.push(c);
        k += 1;
    }
    task.title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    // The checkbox is the truth; a stamp just says when.
    task.done_at = if done { Some(done_stamp.unwrap_or(0)) } else { None };
    if !done && done_stamp.is_some() {
        task.done_at = None;
    }
    Entry { task, extras, raw: None, desk }
}

fn parse_time(s: &str) -> Option<i64> {
    let s = s.trim();
    let dt = ["%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
        .or_else(|| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)))?;
    Local.from_local_datetime(&dt).earliest().map(|d| d.timestamp())
}

fn format_time(t: i64) -> String {
    Local.timestamp_opt(t, 0).single().map(|d| d.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Characters a backslash escapes in a title.
const ESCAPED: [char; 4] = ['\\', '@', '#', '!'];

/// A title as written in the file, so reading it back gives the same title. Without escaping,
/// "Document the @priority(1) syntax" would come back with a priority, "@parent(7)" would make
/// it a subtask, "#ops" a tag, and a comment opener would hide the tasks below it. Markdown
/// viewers show these escapes as the plain characters.
fn escape_title(title: &str) -> String {
    let chars: Vec<char> = title.chars().collect();
    let mut out = String::with_capacity(title.len());
    for (k, &c) in chars.iter().enumerate() {
        let word_start = k == 0 || chars[k - 1].is_whitespace();
        let next = chars.get(k + 1).copied();
        let escape = match c {
            '\\' => next.is_some_and(|n| ESCAPED.contains(&n)),
            '@' => word_start && attribute_at(&chars[k + 1..]),
            '#' => word_start && next.is_some_and(char::is_alphabetic),
            '!' => k > 0 && chars[k - 1] == '<' && chars[k + 1..].starts_with(&['-', '-']),
            _ => false,
        };
        if escape { out.push('\\'); }
        out.push(c);
    }
    out
}

/// Whether the text after an `@` would be read as an attribute: `name(` or a bare `mydesk`.
fn attribute_at(rest: &[char]) -> bool {
    let n = rest.iter().take_while(|c| c.is_ascii_alphanumeric() || **c == '-' || **c == '_').count();
    n > 0 && (rest.get(n) == Some(&'(') || rest[..n].iter().collect::<String>() == "mydesk")
}

/// A one-line value inside `@name(...)` that can't end the line, the value or hide the line.
fn attribute_value(s: &str) -> String {
    one_line(s).replace(['(', ')'], "").replace("<!--", "")
}

/// A link as written in `@link(...)`: one word, with parentheses and comment openers encoded.
fn link_value(link: &str) -> String {
    link.split_whitespace().collect::<Vec<_>>().join("%20").replace('(', "%28").replace(')', "%29").replace("<!--", "%3C!--")
}

impl Entry {
    fn lines(&self) -> Vec<String> {
        if let Some(raw) = &self.raw {
            return raw.clone();
        }
        let t = &self.task;
        let mut line = format!("- [{}] {}", if t.done_at.is_some() { "x" } else { " " }, escape_title(&one_line(&t.title)));
        if let Some(parent) = t.parent_id {
            line += &format!(" @parent({parent}) @position({})", t.position);
        }
        if t.ordered {
            line += " @subtasks(ordered)";
        }
        if let Some(order) = t.manual_order {
            line += &format!(" @order({order})");
        }
        if let Some(p) = t.priority {
            line += &format!(" @priority({p})");
        }
        if let Some(d) = &t.due {
            line += &format!(" @due({d})");
        }
        if let Some(d) = &self.desk {
            line += &format!(" @mydesk({d})");
        }
        if let Some(c) = &t.color {
            line += &format!(" @color({c})");
        }
        for x in &self.extras {
            line += &format!(" {x}");
        }
        if !t.agent.is_empty() {
            line += &format!(" @from({})", attribute_value(&t.agent));
        }
        if !t.link.is_empty() {
            line += &format!(" @link({})", link_value(&t.link));
        }
        line += &format!(" @added({})", format_time(t.created_at));
        if let Some(d) = t.done_at {
            line += &format!(" @done({})", format_time(d));
        }
        if let Some(uid) = &t.uid { line += &format!(" @uid({})", attribute_value(uid)); }
        line += &format!(" @id({})", t.id);
        let mut out = vec![line];
        for l in t.details.trim_end().lines() {
            out.push(if l.trim().is_empty() { String::new() } else { format!("  {l}") });
        }
        if out.len() > 1 && t.details.trim().is_empty() {
            out.truncate(1);
        }
        out
    }
}

impl List {
    pub fn agent_metadata(&self) -> Result<Option<&str>, String> {
        let mut found = None;
        for block in &self.blocks {
            if let Block::Text(line) = block {
                if line.starts_with("<!-- tinytasks-agent-state") {
                    if found.is_some() { return Err(crate::agent_state::error("invalid_metadata", "Duplicate agent-state comments")); }
                    found = Some(line.strip_prefix("<!-- tinytasks-agent-state ").and_then(|s| s.strip_suffix(" -->"))
                        .ok_or_else(|| crate::agent_state::error("invalid_metadata", "Malformed agent-state comment"))?);
                }
            }
        }
        Ok(found)
    }
    pub fn set_agent_metadata(&mut self, json: &str) {
        self.blocks.retain(|b| !matches!(b, Block::Text(t) if t.starts_with("<!-- tinytasks-agent-state ")));
        self.blocks.insert(0, Block::Text(format!("<!-- tinytasks-agent-state {json} -->")));
    }
    pub fn assign_uid(&mut self, id: i64) -> Result<String, String> {
        let e = self.entry_mut(id).ok_or("Task is gone")?;
        if let Some(uid) = &e.task.uid { return Ok(uid.clone()); }
        let uid = crate::agent_state::id(); e.task.uid = Some(uid.clone()); e.raw = None; Ok(uid)
    }
    /// Shared desk metadata lives outside list sections, in a single hidden Markdown line.
    pub fn desk_metadata(&self) -> Option<&str> {
        self.blocks.iter().find_map(|block| match block {
            Block::Text(line) => line.strip_prefix("<!-- tinytasks-desk ")?.strip_suffix(" -->"),
            _ => None,
        })
    }

    pub fn set_desk_metadata(&mut self, json: &str) {
        let line = format!("<!-- tinytasks-desk {json} -->");
        self.blocks.retain(|block| !matches!(block, Block::Text(text) if text.starts_with("<!-- tinytasks-desk ") && text.ends_with(" -->")));
        self.blocks.insert(0, Block::Text(line));
    }

    pub fn tasks(&self) -> impl Iterator<Item = &Task> {
        self.blocks.iter().filter_map(|b| match b {
            Block::Task(e) => Some(&e.task),
            _ => None,
        })
    }

    fn entries_mut(&mut self) -> impl Iterator<Item = &mut Entry> {
        self.blocks.iter_mut().filter_map(|b| match b {
            Block::Task(e) => Some(e),
            _ => None,
        })
    }

    fn position(&self, id: i64) -> Option<usize> {
        self.blocks.iter().position(|b| matches!(b, Block::Task(e) if e.task.id == id))
    }

    fn entry_mut(&mut self, id: i64) -> Option<&mut Entry> {
        self.entries_mut().find(|e| e.task.id == id)
    }

    pub fn get(&self, id: i64) -> Option<Task> {
        self.tasks().find(|t| t.id == id).cloned()
    }

    pub fn open_count(&self) -> usize {
        self.tasks().filter(|t| t.done_at.is_none() && t.parent_id.is_none()).count()
    }

    fn max_id(&self) -> i64 {
        self.tasks().map(|t| t.id).max().unwrap_or(0).max(crate::desk::reserved_id(self)).max(self.id_mark())
    }

    /// The highest id this file has given out, once that task is gone (see `ID_MARK`).
    fn id_mark(&self) -> i64 {
        self.blocks.iter().find_map(|b| match b {
            Block::Text(t) => t.strip_prefix(ID_MARK)?.strip_suffix(" -->")?.trim().parse().ok(),
            _ => None,
        }).unwrap_or(0)
    }

    /// Remembers `top` as given out if no task holds it any more, so it's never handed out again.
    fn keep_id_mark(&mut self, top: i64) {
        if self.max_id() >= top { return; }
        self.blocks.retain(|b| !matches!(b, Block::Text(t) if t.starts_with(ID_MARK)));
        self.blocks.insert(0, Block::Text(format!("{ID_MARK}{top} -->")));
    }

    /// Ids and dates for tasks typed by hand (or by an agent editing the file), and fresh ids
    /// for copy-pasted duplicates. Deterministic for ids, so readers agree before it's saved.
    fn fill_in(&mut self) {
        let mut seen = HashSet::new();
        for e in self.entries_mut() {
            if e.task.id <= 0 || !seen.insert(e.task.id) {
                e.task.id = 0;
                e.raw = None;
            }
        }
        let mut next = self.max_id();
        let t = now();
        for e in self.entries_mut() {
            if e.task.id == 0 {
                next += 1;
                e.task.id = next;
            }
            if e.task.created_at == 0 {
                e.task.created_at = t;
                e.raw = None;
            }
            if e.task.done_at == Some(0) {
                e.task.done_at = Some(t);
                e.raw = None;
            }
        }
        // The desk is for one day: "today" gets the date; an earlier day's desk is cleared
        // (in memory now, in the file on the next write).
        let day = today();
        for e in self.entries_mut() {
            match e.desk.as_deref() {
                Some("today") => {
                    e.desk = Some(day.clone());
                    e.raw = None;
                }
                Some(d) if d != day => {
                    e.desk = None;
                    e.raw = None;
                }
                _ => {}
            }
            e.task.mydesk = e.desk.is_some();
        }
        // A done stamp on an unchecked task: drop it.
        for e in self.entries_mut() {
            if e.task.done_at.is_none() && e.raw.as_ref().is_some_and(|r| r[0].contains("@done(")) {
                e.raw = None;
            }
        }
        // Recover malformed hand-edited relationships as ordinary tasks, never hidden orphans.
        let roots: HashSet<i64> = self.tasks().filter(|t| t.parent_id.is_none()).map(|t| t.id).collect();
        for e in self.entries_mut() {
            if e.task.parent_id.is_some_and(|p| !roots.contains(&p)) {
                e.task.parent_id = None;
                e.raw = None;
            }
        }
        // A hand-edited open subtask must remain reachable even if its parent was checked off.
        let reopen: HashSet<i64> = self.tasks().filter(|t| t.done_at.is_none()).filter_map(|t| t.parent_id).collect();
        for e in self.entries_mut() {
            if reopen.contains(&e.task.id) && e.task.done_at.is_some() {
                e.task.done_at = None;
                e.raw = None;
            }
        }
    }

    pub fn chats(&self) -> Vec<String> {
        let mut names = Vec::new();
        for section in sections(&self.render()) {
            if !names.contains(&section.name) { names.push(section.name); }
        }
        names
    }

    pub fn create_chat(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        valid_chat_name(name)?;
        if self.chats().iter().any(|existing| existing.eq_ignore_ascii_case(name)) {
            return Err("A list with that name already exists.".into());
        }
        // The marker keeps an intentionally empty list through tidy() and cloud round trips.
        self.blocks.extend(["".to_string(), heading_line(name), "".to_string(), "<!-- TinyTasks list -->".to_string()].into_iter().map(Block::Text));
        Ok(())
    }

    /// A list explicitly used by the desktop stays available after its last task is moved.
    pub fn preserve_chat(&mut self, name: &str) {
        let Some(start) = self.blocks.iter().position(|b| matches!(b, Block::Text(text) if heading(text).as_deref() == Some(name))) else { return };
        let end = self.blocks[start + 1..].iter().position(is_heading).map_or(self.blocks.len(), |offset| start + 1 + offset);
        if !self.blocks[start + 1..end].iter().any(|b| matches!(b, Block::Text(text) if text == "<!-- TinyTasks list -->")) {
            self.blocks.insert(start + 1, Block::Text("<!-- TinyTasks list -->".into()));
        }
    }

    pub fn render(&self) -> String {
        let mut lines: Vec<String> = Vec::new();
        let has_tasks = self.tasks().next().is_some();
        let has_header = self.blocks.iter().any(|b| matches!(b, Block::Text(t) if t.starts_with("<!-- TinyTasks")));
        if has_tasks && !has_header {
            lines.extend(HEADER.lines().map(String::from));
            if !self.blocks.first().is_some_and(is_blank) {
                lines.push(String::new());
            }
        }
        for b in &self.blocks {
            match b {
                Block::Text(t) => lines.push(t.clone()),
                Block::Task(e) => lines.extend(e.lines()),
            }
        }
        for old in [LEGACY_HEADER, PREVIOUS_HEADER] {
            let old_lines: Vec<_> = old.lines().collect();
            if let Some(start) = lines.windows(old_lines.len()).position(|window| window.iter().map(String::as_str).eq(old_lines.iter().copied())) {
                lines.splice(start..start+old_lines.len(), HEADER.lines().map(String::from));
            }
        }
        if lines.is_empty() {
            return String::new();
        }
        let nl = if self.crlf { "\r\n" } else { "\n" };
        lines.join(nl) + nl
    }

    /// Puts a task at the end of its chat's section (tasks without a chat go above the first
    /// heading), starting a new `## chat` section if there isn't one.
    fn insert(&mut self, e: Entry) {
        let chat = e.task.chat.clone();
        let first_heading = self.blocks.iter().position(is_heading).unwrap_or(self.blocks.len());
        let (start, end) = if chat.is_empty() {
            (0, first_heading)
        } else if let Some(h) = self.blocks.iter().position(|b| matches!(b, Block::Text(t) if heading(t).as_deref() == Some(&chat))) {
            let next = self.blocks[h + 1..].iter().position(is_heading).map_or(self.blocks.len(), |n| h + 1 + n);
            (h + 1, next)
        } else {
            while self.blocks.last().is_some_and(is_blank) {
                self.blocks.pop();
            }
            if !self.blocks.is_empty() {
                self.blocks.push(Block::Text(String::new()));
            }
            self.blocks.push(Block::Text(heading_line(&chat)));
            self.blocks.push(Block::Text(String::new()));
            self.blocks.push(Block::Task(e));
            return;
        };
        let mut pos = end;
        while pos > start && is_blank(&self.blocks[pos - 1]) {
            pos -= 1;
        }
        let mut new = vec![];
        if pos > 0 && (is_heading(&self.blocks[pos - 1]) || matches!(&self.blocks[pos - 1], Block::Text(t) if t.starts_with("<!--") || t.ends_with("-->"))) {
            new.push(Block::Text(String::new()));
        }
        new.push(Block::Task(e));
        if pos < self.blocks.len() && !is_blank(&self.blocks[pos]) {
            new.push(Block::Text(String::new()));
        }
        self.blocks.splice(pos..pos, new);
    }

    /// Drops `## chat` headings left with nothing under them.
    fn tidy(&mut self) {
        let mut i = 0;
        while i < self.blocks.len() {
            if is_heading(&self.blocks[i]) {
                let next = self.blocks[i + 1..].iter().position(is_heading).map_or(self.blocks.len(), |n| i + 1 + n);
                if self.blocks[i + 1..next].iter().all(is_blank) {
                    let from = if next == self.blocks.len() {
                        // Last section: also drop the blank lines before it.
                        let mut f = i;
                        while f > 0 && is_blank(&self.blocks[f - 1]) {
                            f -= 1;
                        }
                        f
                    } else {
                        i
                    };
                    self.blocks.drain(from..next);
                    i = from;
                    continue;
                }
            }
            i += 1;
        }
    }

    pub fn add(&mut self, t: NewTask) -> i64 {
        let id = self.max_id() + 1;
        let task = Task {
            id,
            uid: None,
            title: one_line(t.title),
            details: t.details.trim_end().to_string(),
            agent: one_line(t.agent),
            chat: one_line(t.chat),
            link: t.link.trim().to_string(),
            created_at: now(),
            done_at: None,
            priority: t.priority,
            due: t.due.map(String::from),
            mydesk: t.mydesk,
            color: None,
            parent_id: None,
            position: 0,
            manual_order: None,
            ordered: false,
        };
        let desk = t.mydesk.then(today);
        self.insert(Entry { task, extras: vec![], raw: None, desk });
        id
    }

    pub fn children(&self, parent_id: i64) -> Vec<Task> {
        let mut children: Vec<Task> = self.tasks().filter(|t| t.parent_id == Some(parent_id)).cloned().collect();
        children.sort_by_key(|t| (t.position, t.id));
        children
    }

    pub fn note_tasks(&self, id: i64) -> Vec<Task> {
        self.get(id).into_iter().chain(self.children(id)).collect()
    }

    pub fn add_subtask(&mut self, parent_id: i64, new: NewTask) -> Result<i64, String> {
        let parent = self.get(parent_id).ok_or("The parent task is gone.")?;
        if parent.parent_id.is_some() { return Err("Subtasks can be added to top-level tasks only.".into()); }
        let position = self.children(parent_id).iter().map(|t| t.position).max().unwrap_or(-1)
            .checked_add(1).ok_or("Too many subtasks to append. Reorder them first.")?;
        let id = self.add(NewTask {
            chat: &parent.chat,
            link: if new.link.is_empty() { &parent.link } else { new.link },
            ..new
        });
        let e = self.entry_mut(id).unwrap();
        e.task.parent_id = Some(parent_id);
        e.task.position = position;
        self.set_done(parent_id, false);
        Ok(id)
    }

    pub fn set_subtask_mode(&mut self, id: i64, ordered: bool) -> Result<(), String> {
        let e = self.entry_mut(id).ok_or("That task is gone.")?;
        if e.task.parent_id.is_some() { return Err("Only top-level tasks have a subtask mode.".into()); }
        if e.task.ordered != ordered {
            e.task.ordered = ordered;
            e.raw = None;
        }
        Ok(())
    }

    /// Require the complete current sibling set so a stale client cannot lose a new child.
    pub fn reorder_subtasks(&mut self, parent_id: i64, ids: &[i64]) -> Result<(), String> {
        let parent = self.get(parent_id).ok_or("The parent task is gone.")?;
        if parent.parent_id.is_some() { return Err("Only top-level tasks have subtasks.".into()); }
        let current: HashSet<i64> = self.children(parent_id).iter().map(|t| t.id).collect();
        let requested: HashSet<i64> = ids.iter().copied().collect();
        if current != requested || requested.len() != ids.len() {
            return Err("Subtasks changed. Refresh and reorder the complete list of subtask IDs.".into());
        }
        for (position, id) in ids.iter().enumerate() {
            let e = self.entry_mut(*id).unwrap();
            if e.task.position != position as i64 {
                e.task.position = position as i64;
                e.raw = None;
            }
        }
        Ok(())
    }

    /// Persist manual display order without moving task lines across list headings.
    pub fn reorder_tasks(&mut self, ids: &[i64], expected_ids: &[i64]) -> Result<(), String> {
        let current: Vec<i64> = for_ui(self).iter().filter(|t| t.parent_id.is_none()).map(|t| t.id).collect();
        let requested: HashSet<i64> = ids.iter().copied().collect();
        if current != expected_ids || requested.len() != ids.len()
            || requested != current.iter().copied().collect() {
            return Err("Tasks changed during dragging. Try again.".into());
        }
        for (order, id) in ids.iter().enumerate() {
            let entry = self.entry_mut(*id).unwrap();
            if entry.task.manual_order != Some(order as i64) {
                entry.task.manual_order = Some(order as i64);
                entry.raw = None;
            }
        }
        Ok(())
    }

    /// Changes a task. A subtask always lives in its parent's list, so moving one to another
    /// list moves its whole family (the same as the window does), whoever asks.
    pub fn update(&mut self, id: i64, mut c: Changes) -> bool {
        if let Some(chat) = c.chat {
            if let Some(parent) = self.get(id).and_then(|t| t.parent_id).filter(|p| self.get(*p).is_some()) {
                if self.get(parent).is_some_and(|p| p.chat != one_line(chat)) {
                    self.apply_update(parent, Changes { chat: Some(chat), ..Default::default() });
                }
                c.chat = None;
            }
        }
        self.apply_update(id, c)
    }

    fn apply_update(&mut self, id: i64, c: Changes) -> bool {
        let Some(pos) = self.position(id) else { return false };
        let Block::Task(e) = &mut self.blocks[pos] else { return false };
        e.raw = None;
        if c.color.is_some() {
            // A color TinyTasks didn't know is replaced, not kept beside the new one.
            e.extras.retain(|x| !x.starts_with("@color("));
        }
        let t = &mut e.task;
        if let Some(v) = c.title {
            t.title = one_line(v);
        }
        if let Some(v) = c.agent {
            t.agent = one_line(v);
        }
        if let Some(v) = c.details {
            t.details = v.trim_end().to_string();
        }
        if let Some(v) = c.link {
            t.link = v.trim().to_string();
        }
        if let Some(v) = c.priority {
            t.priority = v;
        }
        if let Some(v) = c.due {
            t.due = v.map(String::from);
        }
        if let Some(v) = c.color {
            t.color = v.filter(|c| valid_color(c)).map(String::from);
        }
        if let Some(v) = c.mydesk {
            t.mydesk = v;
            e.desk = v.then(today);
        }
        if let Some(chat) = c.chat.map(one_line).filter(|c| *c != t.chat) {
            let Block::Task(mut e) = self.blocks.remove(pos) else { unreachable!() };
            if pos < self.blocks.len() && pos > 0 && is_blank(&self.blocks[pos - 1]) && is_blank(&self.blocks[pos]) {
                self.blocks.remove(pos);
            }
            e.task.chat = chat;
            self.insert(e);
            self.tidy();
        }
        if let Some(chat) = c.chat {
            let children = self.children(id);
            for child in children {
                self.apply_update(child.id, Changes { chat: Some(chat), ..Default::default() });
            }
        }
        true
    }

    pub fn set_done(&mut self, id: i64, done: bool) -> bool {
        let Some(e) = self.entry_mut(id) else { return false };
        if e.task.done_at.is_some() != done {
            e.task.done_at = done.then(now);
            e.raw = None;
        }
        let parent_id = e.task.parent_id;
        if done {
            for e in self.entries_mut().filter(|e| e.task.parent_id == Some(id)) {
                if e.task.done_at.is_none() { e.task.done_at = Some(now()); e.raw = None; }
            }
        } else if let Some(parent_id) = parent_id {
            if let Some(parent) = self.entry_mut(parent_id) {
                if parent.task.done_at.is_some() { parent.task.done_at = None; parent.raw = None; }
            }
        }
        true
    }

    pub fn delete(&mut self, id: i64) -> bool {
        let Some(pos) = self.position(id) else { return false };
        let uids: Vec<String> = self.note_tasks(id).into_iter().filter_map(|t| t.uid).collect();
        let top = self.max_id();
        self.blocks.remove(pos);
        self.blocks.retain(|b| !matches!(b, Block::Task(e) if e.task.parent_id == Some(id)));
        // Don't leave a double blank line behind.
        if pos < self.blocks.len() && pos > 0 && is_blank(&self.blocks[pos - 1]) && is_blank(&self.blocks[pos]) {
            self.blocks.remove(pos);
        }
        self.tidy();
        self.keep_id_mark(top);
        self.forget_agent_records(&uids);
        true
    }

    /// Deleted tasks leave nothing they said in the agent metadata (see `agent_state::forget_tasks`).
    fn forget_agent_records(&mut self, uids: &[String]) {
        if uids.is_empty() { return; }
        let Ok(mut state) = crate::agent_state::load(self) else { return };
        if crate::agent_state::forget_tasks(&mut state, uids) { let _ = crate::agent_state::save(self, &state); }
    }

    /// Exactly these tasks on the desk; everything else off it.
    pub fn set_desk(&mut self, ids: &[i64]) {
        for e in self.entries_mut() {
            let on = ids.contains(&e.task.id);
            if e.task.mydesk != on {
                e.task.mydesk = on;
                e.desk = on.then(today);
                e.raw = None;
            }
        }
    }
}

const DAY: i64 = 86400;

/// What the window shows: every open task plus things finished in the last week, newest first.
pub fn for_ui(list: &List) -> Vec<Task> {
    let cutoff = now() - 7 * DAY;
    let roots: HashSet<i64> = list.tasks().filter(|t| t.parent_id.is_none() && t.done_at.is_none_or(|d| d > cutoff)).map(|t| t.id).collect();
    let mut v: Vec<Task> = list.tasks().filter(|t| roots.contains(&t.id) || t.parent_id.is_some_and(|p| roots.contains(&p))).cloned().collect();
    v.sort_by_key(|t| t.manual_order.unwrap_or(i64::MAX));
    v
}

/// For agents. `status`: "open", "done" or anything else for both; finished tasks only from
/// the last two weeks. `chat`: case-insensitive substring. Most urgent first.
pub fn for_agents(list: &List, status: &str, chat: Option<&str>, desk_only: bool) -> Vec<Task> {
    let cutoff = now() - 14 * DAY;
    let chat = chat.map(str::to_lowercase);
    let mut v: Vec<Task> = list
        .tasks()
        .filter(|t| match status {
            "open" => t.done_at.is_none(),
            "done" => t.done_at.is_some(),
            _ => true,
        })
        .filter(|t| t.done_at.is_none_or(|d| d > cutoff))
        .filter(|t| chat.as_deref().is_none_or(|c| t.chat.to_lowercase().contains(c)))
        .filter(|t| !desk_only || t.mydesk)
        .cloned()
        .collect();
    v.sort_by_key(|t| {
        (t.done_at.is_some(), t.priority.is_none(), t.priority, std::cmp::Reverse(t.done_at.unwrap_or(t.created_at)))
    });
    v.truncate(200);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# My list\n\nSome notes I keep here.\n\n- [ ] Mine @added(2026-11-04 09:00) @id(3)\n\n## Billing\n\n- [ ] Add key @priority(1) @repeat(weekly) #ops @from(claude-code) @link(https://x.com/a_(b)) @added(2026-11-04 10:12) @id(7)\n  Line one (with parens)\n\n  Line three\n- [x] Approve PR @from(codex) @added(2026-11-04 09:49) @done(2026-11-04 10:12) @id(4)\n\n## Other\n\nfree text\n";

    #[test]
    fn upgrades_only_the_exact_managed_header() {
        for newline in ["\n", "\r\n"] {
            let old = format!("{LEGACY_HEADER}\n\n{SAMPLE}").replace('\n', newline);
            let expected = format!("{HEADER}\n\n{SAMPLE}").replace('\n', newline);
            let upgraded = parse(&old).render();
            assert_eq!(upgraded, expected);
            assert_eq!(parse(&upgraded).render(), expected);
        }
        let custom = format!("{}\n\n{SAMPLE}", LEGACY_HEADER.replace("You may edit", "Ask before editing"));
        assert_eq!(parse(&custom).render(), custom);
    }

    #[test]
    fn untouched_files_round_trip() {
        let list = parse(SAMPLE);
        // Has tasks but no header yet, so only the header is added.
        let out = list.render();
        assert!(out.starts_with("<!-- TinyTasks"));
        assert!(out.ends_with(SAMPLE));
        let again = parse(&out).render();
        assert_eq!(again, out);
    }

    #[test]
    fn reads_attributes() {
        let list = parse(SAMPLE);
        let t = list.get(7).unwrap();
        assert_eq!(t.title, "Add key");
        assert_eq!(t.chat, "Billing");
        assert_eq!(t.priority, Some(1));
        assert_eq!(t.agent, "claude-code");
        assert_eq!(t.link, "https://x.com/a_(b)");
        assert_eq!(t.details, "Line one (with parens)\n\nLine three");
        assert!(list.get(4).unwrap().done_at.is_some());
        assert_eq!(list.get(3).unwrap().chat, "");
    }

    #[test]
    fn sticky_colors_are_kept_on_the_task_line() {
        let mut list = parse("- [ ] Plain @added(2026-11-04 09:00) @id(1)\n- [ ] Odd @color(chartreuse) @added(2026-11-04 09:00) @id(2)\n");
        assert_eq!(list.get(2).unwrap().color, None);
        assert!(list.render().contains("Odd @color(chartreuse) @added"), "an unknown color is left alone");
        assert!(list.update(1, Changes { color: Some(Some("purple")), ..Default::default() }));
        assert!(list.update(2, Changes { color: Some(Some("blue")), ..Default::default() }));
        let out = list.render();
        assert!(out.contains("- [ ] Plain @color(purple) @added"), "{out}");
        assert!(out.contains("- [ ] Odd @color(blue) @added") && !out.contains("chartreuse"), "{out}");
        let mut list = parse(&out);
        assert_eq!(list.get(1).unwrap().color.as_deref(), Some("purple"));
        assert!(list.update(1, Changes { color: Some(None), ..Default::default() }));
        assert!(!list.render().contains("@color(purple)"));
    }

    #[test]
    fn edits_keep_unknown_bits_and_fill_ids() {
        let mut list = parse(SAMPLE);
        assert!(list.update(7, Changes { due: Some(Some("2026-11-06")), mydesk: Some(true), ..Default::default() }));
        let out = list.render();
        assert!(out.contains("@repeat(weekly) #ops"), "{out}");
        assert!(out.contains(&format!("@due(2026-11-06) @mydesk({})", today())), "{out}");
        assert!(out.contains("@link(https://x.com/a_%28b%29)"), "{out}");
        assert!(out.contains("free text"));

        let mut list = parse("- [ ] typed by hand\n- [ ] another\n");
        assert_eq!(list.tasks().map(|t| t.id).collect::<Vec<_>>(), vec![1, 2]);
        let id = list.add(NewTask { title: "new", details: "", agent: "x", chat: "Chat A", link: "", priority: None, due: None, mydesk: false });
        assert_eq!(id, 3);
        let out = list.render();
        assert!(out.contains("## Chat A\n\n- [ ] new"), "{out}");
        assert!(out.contains("typed by hand @added("), "{out}");
    }

    #[test]
    fn the_desk_lasts_a_day() {
        let text = format!(
            "- [ ] old @mydesk(2020-01-01) @added(2026-11-04 09:00) @id(1)\n\
             - [ ] typed @mydesk(today) @added(2026-11-04 09:00) @id(2)\n\
             - [ ] bare @mydesk @added(2026-11-04 09:00) @id(3)\n\
             - [ ] current @mydesk({}) @added(2026-11-04 09:00) @id(4)\n",
            today()
        );
        let list = parse(&text);
        let desk: Vec<i64> = list.tasks().filter(|t| t.mydesk).map(|t| t.id).collect();
        assert_eq!(desk, vec![2, 3, 4]);
        let out = list.render();
        assert!(!out.contains("2020-01-01"), "{out}");
        assert_eq!(out.matches(&format!("@mydesk({})", today())).count(), 3, "{out}");
        assert!(!out.contains("@mydesk(today)") || out.contains("write @mydesk(today)"), "{out}");
    }

    #[test]
    fn moving_and_deleting_tidy_up() {
        let mut list = parse(SAMPLE);
        list.update(7, Changes { chat: Some("Other"), ..Default::default() });
        list.delete(4);
        let out = list.render();
        assert!(!out.contains("## Billing"), "{out}");
        assert!(out.contains("## Other\n\nfree text\n\n- [ ] Add key") || out.contains("## Other\n\nfree text\n- [ ] Add key"), "{out}");
        let mut list = parse(&out);
        list.add(NewTask { title: "top", details: "", agent: "", chat: "", link: "", priority: None, due: None, mydesk: true });
        let out = list.render();
        assert!(out.contains("- [ ] Mine"), "{out}");
        assert!(out.find("- [ ] top").unwrap() < out.find("## Other").unwrap(), "{out}");
    }

    fn new_task(title: &str) -> NewTask<'_> {
        NewTask { title, details: "", agent: "", chat: "", link: "", priority: None, due: None, mydesk: false }
    }

    #[test]
    fn subtasks_round_trip_with_details_and_parent_context() {
        let mut list = parse(SAMPLE);
        let id = list.add_subtask(7, NewTask { details: "First line\nSecond line", ..new_task("Child") }).unwrap();
        list.set_subtask_mode(7, true).unwrap();
        let out = list.render();
        let restored = parse(&out);
        let child = restored.get(id).unwrap();
        assert_eq!(child.parent_id, Some(7));
        assert_eq!(child.position, 0);
        assert_eq!(child.chat, "Billing");
        assert_eq!(child.link, "https://x.com/a_(b)");
        assert_eq!(child.details, "First line\nSecond line");
        assert!(restored.get(7).unwrap().ordered);
        assert_eq!(restored.render(), out);
        assert!(out.contains("@repeat(weekly) #ops"));
        list.update(7, Changes { chat: Some("New chat"), ..Default::default() });
        assert_eq!(list.get(id).unwrap().chat, "New chat");
    }

    #[test]
    fn manual_task_order_round_trips_without_moving_lists_or_children() {
        let mut list = parse("## First\nNotes stay here.\n- [ ] A @id(1) @repeat(weekly)\n  Task details\n- [ ] Child @id(3) @parent(1) @position(0)\n## Second\n- [ ] B @id(2)\n");
        list.reorder_tasks(&[2, 1], &[1, 2]).unwrap();
        let saved = list.render();
        let mut restored = parse(&saved);
        assert_eq!(for_ui(&restored).iter().filter(|t| t.parent_id.is_none()).map(|t|t.id).collect::<Vec<_>>(), vec![2,1]);
        assert_eq!(restored.get(1).unwrap().chat, "First");
        assert_eq!(restored.get(2).unwrap().chat, "Second");
        assert_eq!(restored.children(1)[0].id, 3);
        assert_eq!(restored.get(1).unwrap().details, "Task details");
        assert!(saved.contains("@repeat(weekly)"));
        assert!(saved.contains("Notes stay here."));
        for (ids, expected) in [(vec![1,2], vec![1,2]), (vec![1,1], vec![2,1]), (vec![3,1], vec![2,1]), (vec![1], vec![2,1])] {
            assert!(restored.reorder_tasks(&ids, &expected).is_err());
            assert_eq!(restored.render(), saved);
        }
        restored.add(new_task("New task"));
        assert!(restored.reorder_tasks(&[1,2], &[2,1]).is_err());
        assert_eq!(for_ui(&restored).iter().filter(|t| t.parent_id.is_none()).map(|t|t.id).collect::<Vec<_>>(), vec![2,1,4]);
    }

    #[test]
    fn reordering_is_exact_and_preserves_file_order_and_mode_switches() {
        let mut list = parse("");
        let parent = list.add(new_task("Parent"));
        let a = list.add_subtask(parent, new_task("A")).unwrap();
        let b = list.add_subtask(parent, new_task("B")).unwrap();
        let file_order = list.tasks().map(|t| t.id).collect::<Vec<_>>();
        list.reorder_subtasks(parent, &[b, a]).unwrap();
        list.set_subtask_mode(parent, true).unwrap();
        list.set_subtask_mode(parent, false).unwrap();
        let restored = parse(&list.render());
        assert_eq!(restored.children(parent).iter().map(|t| t.id).collect::<Vec<_>>(), vec![b, a]);
        assert_eq!(list.tasks().map(|t| t.id).collect::<Vec<_>>(), file_order);
        let before = list.render();
        for ids in [vec![a], vec![a, a], vec![b, parent], vec![b, a, 99]] {
            assert!(list.reorder_subtasks(parent, &ids).is_err());
            assert_eq!(list.render(), before);
        }
        let c = list.add_subtask(parent, new_task("C")).unwrap();
        assert_eq!(list.get(c).unwrap().position, 2);
        assert!(list.reorder_subtasks(parent, &[b, a]).is_err());
    }

    #[test]
    fn parent_completion_and_reopening_keep_children_reachable() {
        let mut list = parse("");
        let parent = list.add(new_task("Parent"));
        let child = list.add_subtask(parent, new_task("Child")).unwrap();
        assert_eq!(list.open_count(), 1);
        list.set_done(child, true);
        assert!(list.get(parent).unwrap().done_at.is_none());
        list.set_done(child, false);
        list.set_done(parent, true);
        assert!(list.get(child).unwrap().done_at.is_some());
        assert_eq!(list.open_count(), 0);
        list.set_done(child, false);
        assert!(list.get(parent).unwrap().done_at.is_none());
        list.set_done(parent, true);
        list.add_subtask(parent, new_task("New step")).unwrap();
        assert!(list.get(parent).unwrap().done_at.is_none());
    }

    #[test]
    fn deleting_a_parent_removes_children_but_not_other_tasks() {
        let mut list = parse("");
        let parent = list.add(new_task("Parent"));
        let child = list.add_subtask(parent, new_task("Child")).unwrap();
        let other = list.add(new_task("Other"));
        assert!(list.add_subtask(child, new_task("Too deep")).is_err());
        assert!(list.set_subtask_mode(child, true).is_err());
        list.delete(parent);
        assert!(list.get(child).is_none());
        assert!(list.get(other).is_some());
    }

    #[test]
    fn completed_children_stay_with_open_parents_beyond_retention() {
        let list = parse("- [ ] Parent @added(2020-01-01 00:00) @id(1)\n- [x] Child @parent(1) @position(0) @added(2020-01-01 00:00) @done(2020-01-01 00:00) @id(2)\n");
        assert_eq!(for_ui(&list).len(), 2);
        assert_eq!(list.note_tasks(1).len(), 2);
        assert_eq!(list.note_tasks(2).len(), 1);
        assert!(list.note_tasks(99).is_empty());
    }

    #[test]
    fn broken_manual_parent_links_become_visible_roots() {
        let list = parse("- [ ] Orphan @parent(99) @id(1)\n- [ ] Self @parent(2) @id(2)\n- [ ] Cycle A @parent(4) @id(3)\n- [ ] Cycle B @parent(3) @id(4)\n");
        assert!(list.tasks().all(|t| t.parent_id.is_none()));
        assert_eq!(for_ui(&list).len(), 4);
    }

    #[test]
    fn empty_lists_survive_round_trips_and_moving_the_last_family() {
        let mut list = parse("");
        list.create_chat("Launch").unwrap();
        list.create_chat("Later").unwrap();
        assert!(list.create_chat(" launch ").is_err());
        assert!(list.create_chat("Bad\nheading").is_err());
        let parent = list.add(NewTask { chat: "Launch", ..new_task("Ship") });
        let child = list.add_subtask(parent, new_task("Review")).unwrap();
        list.update(parent, Changes { chat: Some("Later"), agent: Some("codex"), ..Default::default() });
        let restored = parse(&list.render());
        assert_eq!(restored.chats(), vec!["Launch", "Later"]);
        assert_eq!(restored.get(parent).unwrap().chat, "Later");
        assert_eq!(restored.get(child).unwrap().chat, "Later");
        assert_eq!(restored.get(parent).unwrap().agent, "codex");
        assert_eq!(restored.children(parent).len(), 1);
    }

    #[test]
    fn desktop_moves_preserve_existing_lists_without_duplicate_markers() {
        let mut list = parse("## Source\n\n- [ ] Move me @id(1)\n\n## Destination\n\n");
        list.preserve_chat("Source");
        list.preserve_chat("Source");
        list.preserve_chat("Destination");
        list.update(1, Changes { chat: Some("Destination"), ..Default::default() });
        let text = list.render();
        assert_eq!(text.matches("<!-- TinyTasks list -->").count(), 2);
        let restored = parse(&text);
        assert_eq!(restored.chats(), vec!["Source", "Destination"]);
        assert_eq!(restored.get(1).unwrap().chat, "Destination");
    }

    #[test]
    fn managing_lists_preserves_raw_sections_and_personal_tasks() {
        let preamble = "<!-- Notes\r\n## Not a list\r\n-->\r\nKeep this introduction.\r\n\r\n";
        let personal = "- [ ] Mine @id(1) @odd(keep)\r\n  My details\r\n\r\n";
        let named = "## Launch\r\n\r\nList notes\r\n- [ ] Parent @id(2) @subtasks(ordered)\r\n- [x] Child @id(3) @parent(2) @position(0)\r\n  Nested details\r\n\r\n```\r\n## Example heading\r\n```\r\n\r\n";
        let later = "## Later\r\n<!-- TinyTasks list -->\r\n";
        let text = format!("{preamble}{personal}{named}{later}");
        assert_eq!(parse(&text).chats(), vec!["", "Launch", "Later"]);
        let (remaining, removed) = split_chat(&text, "Launch").unwrap();
        assert_eq!(removed, named);
        assert_eq!(remaining, format!("{preamble}{personal}{later}"));
        let (remaining, removed) = split_chat(&text, "").unwrap();
        assert_eq!(removed, format!("## Personal\r\n\r\n{personal}"));
        assert_eq!(remaining, format!("{preamble}{named}{later}"));
        assert_eq!(rename_chat_text(&text, "Launch", "Ship").unwrap(), text.replacen("## Launch", "## Ship", 1));
        assert_eq!(rename_chat_text(&text, "", "Home").unwrap(), format!("{preamble}## Home\r\n{personal}{named}{later}"));
        assert!(rename_chat_text(&text, "Launch", "later").is_err());
        assert!(rename_chat_text(&text, "Launch", "Bad\nname").is_err());
        assert!(rename_chat_text(&text, "Missing", "New").is_err());
        assert!(split_chat(&text, "Missing").is_err());
    }

    #[test]
    fn duplicate_list_sections_move_together_without_changing_other_lists() {
        let text = "## A\n- [ ] One @id(1)\n\n## B\nKeep me\n\n## A\n- [x] Two @id(2)\n";
        let (remaining, removed) = split_chat(text, "A").unwrap();
        assert_eq!(remaining, "## B\nKeep me\n\n");
        assert_eq!(removed, "## A\n- [ ] One @id(1)\n\n## A\n- [x] Two @id(2)\n");
        assert_eq!(rename_chat_text(text, "A", "Renamed").unwrap().matches("## Renamed").count(), 2);
    }

    // ---- review fixes (Dec 2026) ----

    #[test]
    fn titles_links_and_agents_come_back_exactly() {
        let titles = [
            "Document the @priority(1) syntax",
            "Use @parent(7) @position(0) here",
            "@mydesk is a word, @mydesk(2020-01-01) too",
            "Tag #ops and #1 and C#",
            "Hide <!-- this",
            "x <!-- y --> z",
            "--> closes nothing",
            "A \\@ backslash, \\\\ two, \\#, <\\!-- and a last \\",
            "email a@b.com and @john",
            "```fence in a title",
        ];
        let mut list = parse("## Keep\n\n- [ ] Neighbor @id(50)\n");
        let mut ids = vec![];
        for title in titles {
            ids.push(list.add(NewTask { title, agent: "odd (agent) <!-- x", link: "https://x.com/a(b)?q=<!--c", chat: "Keep", ..new_task("") }));
        }
        let text = list.render();
        let restored = parse(&text);
        for (id, title) in ids.iter().zip(titles) {
            let t = restored.get(*id).unwrap_or_else(|| panic!("{title:?} lost:\n{text}"));
            assert_eq!(t.title, title, "{text}");
            assert_eq!((t.priority, t.parent_id, t.due.as_deref(), t.mydesk), (None, None, None, false), "{title:?}");
            assert_eq!(t.link, "https://x.com/a(b)?q=<!--c");
            assert!(!t.agent.contains("<!--") && !t.agent.contains('('));
            assert_eq!(t.chat, "Keep");
        }
        assert_eq!(restored.tasks().count(), titles.len() + 1, "{text}");
        assert_eq!(restored.get(50).unwrap().title, "Neighbor");
        assert_eq!(parse(&text).render(), text, "stable once written");
        // A line break in a link can't start a new line (or a heading) in the file.
        let mut list = parse("");
        let id = list.add(NewTask { link: "https://a.com/x\n## Injected\n- [ ] fake", ..new_task("Linked") });
        let restored = parse(&list.render());
        assert_eq!(restored.tasks().count(), 1);
        assert_eq!(restored.chats(), vec![""]);
        assert!(!restored.get(id).unwrap().link.contains('\n'));
    }

    #[test]
    fn list_names_with_comment_openers_stay_visible() {
        let mut list = parse("");
        list.create_chat("Notes <!-- draft").unwrap();
        let id = list.add(NewTask { chat: "Notes <!-- draft", ..new_task("Inside") });
        let other = list.add(NewTask { chat: "Later", ..new_task("Later task") });
        let restored = parse(&list.render());
        assert_eq!(restored.chats(), vec!["Notes <!-- draft", "Later"]);
        assert_eq!(restored.get(id).unwrap().chat, "Notes <!-- draft");
        assert_eq!(restored.get(other).unwrap().chat, "Later");
    }

    #[test]
    fn fences_and_comments_in_details_never_take_the_next_list() {
        let text = "## A\n\n- [ ] Has an example @id(1)\n  ```js\n  let unfinished = true;\n  <!-- also open\n\n## B\n\n- [ ] Stays @id(2)\n- [ ] Stays too @id(3)\n";
        let list = parse(text);
        assert_eq!(list.chats(), vec!["A", "B"]);
        assert_eq!(list.get(2).unwrap().chat, "B");
        let (remaining, removed) = split_chat(text, "A").unwrap();
        assert!(removed.contains("Has an example") && !removed.contains("Stays"), "{removed}");
        assert_eq!(parse(&remaining).tasks().map(|t| t.id).collect::<Vec<_>>(), vec![2, 3]);
        let (remaining, _) = split_chat(text, "B").unwrap();
        assert_eq!(parse(&remaining).tasks().map(|t| t.id).collect::<Vec<_>>(), vec![1]);
        // Archiving through the files gives the same cut.
        let dir = archive_test_folder();
        let (active, archive, journal) = (dir.join("tasks.md"), dir.join("archive.md"), dir.join("pending.json"));
        fs::write(&active, text).unwrap();
        archive_chat_files(&active, &archive, &journal, text, "A").unwrap();
        let left = parse(&read(&active).unwrap());
        assert_eq!(left.tasks().map(|t| t.id).collect::<Vec<_>>(), vec![2, 3]);
        assert_eq!(parse(&read(&archive).unwrap()).tasks().map(|t| t.id).collect::<Vec<_>>(), vec![1]);
        fs::remove_dir_all(dir).unwrap();
        // Hidden text that really is outside any task still hides headings, for both readers.
        let hidden = "## A\n- [ ] One @id(1)\n```\n## Not a list\n- [ ] not a task\n```\n## B\n- [ ] Two @id(2)\n";
        assert_eq!(parse(hidden).chats(), vec!["A", "B"]);
        assert_eq!(parse(&split_chat(hidden, "A").unwrap().0).tasks().map(|t| t.id).collect::<Vec<_>>(), vec![2]);
        assert!(split_chat(hidden, "A").unwrap().1.contains("## Not a list"));
    }

    #[test]
    fn deleted_ids_are_never_given_out_again() {
        let mut list = parse("- [ ] Keep @id(1)\n- [ ] Top @id(42)\n");
        assert!(list.delete(42));
        let text = list.render();
        assert!(text.contains("<!-- tinytasks-last-id 42 -->"), "{text}");
        let mut list = parse(&text);
        assert_eq!(list.add(new_task("New")), 43);
        // Deleting a lower id doesn't need the mark to move.
        list.delete(1);
        assert_eq!(parse(&list.render()).add(new_task("Next")), 44);
        // Deleting a whole list keeps the mark too, and the rest of the file byte for byte.
        let text = "Intro\n\n- [ ] Personal @id(3)\n\n## Gone\n- [ ] Highest @id(9)\n";
        let after = keep_id_mark_text(text, split_chat(text, "Gone").unwrap().0);
        assert_eq!(after, "<!-- tinytasks-last-id 9 -->\nIntro\n\n- [ ] Personal @id(3)\n\n");
        assert_eq!(parse(&after).add(new_task("New")), 10);
        // An existing mark is updated in place, not duplicated.
        let again = keep_id_mark_text(&format!("{after}## X\n- [ ] Higher @id(12)\n"), after.clone());
        assert_eq!(again.matches("tinytasks-last-id").count(), 1);
        assert!(again.contains("last-id 12"));
    }

    fn folder_test() -> (PathBuf, PathBuf, PathBuf) {
        let dir = archive_test_folder();
        let (from, to) = (dir.join("from"), dir.join("to"));
        fs::create_dir_all(&from).unwrap();
        fs::create_dir_all(&to).unwrap();
        (dir, from, to)
    }

    #[test]
    fn switching_folders_never_starts_empty_when_the_list_cant_be_read() {
        let (dir, from, to) = folder_test();
        let setting = dir.join("file");
        let old = from.join("tasks.md");
        // A chosen file that's gone (sync app offline): no switch, nothing written.
        assert!(use_folder_in(&old, true, &to, &setting).is_err());
        assert!(!to.join("tasks.md").exists() && !setting.exists());
        // Not UTF-8: same.
        fs::write(&old, [0xff, 0xfe, 0x00, b'x']).unwrap();
        assert!(use_folder_in(&old, true, &to, &setting).is_err());
        assert!(!to.join("tasks.md").exists() && !setting.exists());
        // A folder where the file should be (can't be read): same.
        let blocked = from.join("blocked");
        fs::create_dir_all(blocked.join("tasks.md")).unwrap();
        assert!(use_folder_in(&blocked.join("tasks.md"), true, &to, &setting).is_err());
        assert!(!setting.exists());
        // An empty tasks.md put there on purpose: use it, and say the old list stays.
        fs::write(to.join("tasks.md"), "").unwrap();
        let msg = use_folder_in(&old, true, &to, &setting).unwrap();
        assert!(msg.contains("couldn't be read"), "{msg}");
        assert_eq!(fs::read_to_string(&setting).unwrap(), to.join("tasks.md").to_string_lossy());
        assert_eq!(fs::read(&old).unwrap(), [0xff, 0xfe, 0x00, b'x']);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn switching_folders_moves_a_readable_list_or_uses_the_one_there() {
        let (dir, from, to) = folder_test();
        let setting = dir.join("file");
        let old = from.join("tasks.md");
        fs::write(&old, "- [ ] Mine @id(1)\n").unwrap();
        let msg = use_folder_in(&old, true, &to, &setting).unwrap();
        assert!(msg.starts_with("Moved your 1 tasks"), "{msg}");
        assert_eq!(parse(&fs::read_to_string(to.join("tasks.md")).unwrap()).get(1).unwrap().title, "Mine");
        // A folder that already has a list is used even if the current one can't be read.
        let other = dir.join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("tasks.md"), "- [ ] Theirs @id(1)\n").unwrap();
        let msg = use_folder_in(&from.join("missing.md"), true, &other, &setting).unwrap();
        assert!(msg.starts_with("Using the list already in that folder (1 open)."), "{msg}");
        assert_eq!(fs::read_to_string(&setting).unwrap(), other.join("tasks.md").to_string_lossy());
        fs::remove_dir_all(dir).unwrap();
    }

    fn archive_test_folder() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tinytasks-archive-{}-{}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn archive_appends_the_original_structure_and_leaves_other_sections_untouched() {
        let dir = archive_test_folder();
        let (active, archive, journal) = (dir.join("tasks.md"), dir.join("archive.md"), dir.join("pending.json"));
        let text = "## Keep\n- [ ] Stay @id(8)\n\n## Ship\nNotes\n- [ ] Parent @subtasks(ordered) @id(1)\n- [x] Child @parent(1) @position(0) @id(2)\n  Details\n";
        fs::write(&active, text).unwrap();
        fs::write(&archive, "Earlier archive\n").unwrap();
        archive_chat_files(&active, &archive, &journal, text, "Ship").unwrap();
        assert_eq!(read(&active).unwrap(), "## Keep\n- [ ] Stay @id(8)\n\n");
        assert_eq!(read(&archive).unwrap(), format!("Earlier archive\n\n{}", &text[text.find("## Ship").unwrap()..]));
        assert!(!journal.exists());
        assert!(archive_chat_files(&active, &archive, &journal, &read(&active).unwrap(), "Ship").is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn interrupted_archive_recovers_once_and_detects_concurrent_edits() {
        let dir = archive_test_folder();
        let (active, archive, journal) = (dir.join("tasks.md"), dir.join("archive.md"), dir.join("pending.json"));
        let pending = ArchiveMove { active: active.clone(), archive: archive.clone(), active_before: "## Move\n- [ ] One\n".into(), active_after: String::new(), archive_before: String::new(), archive_after: "## Move\n- [ ] One\n".into() };
        fs::write(&active, &pending.active_before).unwrap();
        fs::write(&archive, &pending.archive_after).unwrap();
        fs::write(&journal, serde_json::to_string(&pending).unwrap()).unwrap();
        recover_archive(&journal).unwrap();
        recover_archive(&journal).unwrap();
        assert_eq!(read(&active).unwrap(), "");
        assert_eq!(read(&archive).unwrap(), pending.archive_after);
        fs::write(&journal, serde_json::to_string(&pending).unwrap()).unwrap();
        fs::write(&active, "A concurrent edit\n").unwrap();
        assert!(recover_archive(&journal).is_err());
        assert_eq!(read(&active).unwrap(), "A concurrent edit\n");
        assert_eq!(read(&archive).unwrap(), pending.archive_after);
        assert!(journal.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_archive_write_keeps_active_tasks_and_a_recoverable_move() {
        let dir = archive_test_folder();
        let (active, archive, journal) = (dir.join("tasks.md"), dir.join("missing/archive.md"), dir.join("pending.json"));
        let text = "## Ship\n- [ ] Keep safe\n";
        fs::write(&active, text).unwrap();
        // A file blocks creation of the archive's parent directory.
        fs::write(dir.join("missing"), "blocked").unwrap();
        assert!(archive_chat_files(&active, &archive, &journal, text, "Ship").is_err());
        assert_eq!(read(&active).unwrap(), text);
        fs::remove_file(dir.join("missing")).unwrap();
        if journal.exists() { recover_archive(&journal).unwrap(); }
        else { archive_chat_files(&active, &archive, &journal, text, "Ship").unwrap(); }
        // Id 1 was given out; the mark keeps it from being given out again.
        assert_eq!(read(&active).unwrap(), "<!-- tinytasks-last-id 1 -->\n");
        assert_eq!(read(&archive).unwrap(), text);
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_broken_location_setting_is_an_error_not_the_default_list() {
        let dir = archive_test_folder();
        let setting = dir.join("file");
        assert_eq!(location_from(&setting).unwrap().1, false); // no setting yet: the default list
        fs::write(&setting, "").unwrap();
        assert!(location_from(&setting).is_err());
        fs::write(&setting, "relative/tasks.md").unwrap();
        assert!(location_from(&setting).is_err());
        let list = dir.join("tasks.md");
        fs::write(&setting, list.to_string_lossy().as_bytes()).unwrap();
        assert_eq!(location_from(&setting).unwrap(), (list, true));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_empty_list_in_use_is_switched_to_not_joined() {
        let dir = archive_test_folder();
        let (from, to) = (dir.join("from"), dir.join("to"));
        fs::create_dir(&from).unwrap();
        fs::create_dir(&to).unwrap();
        let setting = dir.join("file");
        let old = from.join("tasks.md");
        let meta = |u: &str| format!("<!-- tinytasks-agent-state {{\"schema_version\":1,\"store_uuid\":\"{u}\",\"task_sources\":{{}},\"request_ledger\":[]}} -->\n");
        fs::write(&old, format!("{}- [ ] Mine @id(1)\n", meta("11111111-1111-4111-8111-111111111111"))).unwrap();
        let theirs = format!("{}## Work\n\n## Home\n", meta("22222222-2222-4222-8222-222222222222"));
        fs::write(to.join("tasks.md"), &theirs).unwrap();
        let msg = use_folder_in(&old, true, &to, &setting).unwrap();
        assert!(msg.starts_with("Using the list already in that folder"), "{msg}");
        assert_eq!(read(&to.join("tasks.md")).unwrap(), theirs);
        // A file with only the header counts as empty: the list moves in without a second header.
        fs::write(to.join("tasks.md"), format!("{HEADER}\n")).unwrap();
        fs::write(&setting, "").unwrap();
        use_folder_in(&old, true, &to, &setting).unwrap();
        let moved = read(&to.join("tasks.md")).unwrap();
        assert!(moved.matches("<!-- TinyTasks:").count() <= 1, "{moved}");
        assert!(moved.contains("Mine"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_stuck_archive_can_be_set_aside_without_losing_tasks() {
        let dir = archive_test_folder();
        let (active, archive, journal) = (dir.join("tasks.md"), dir.join("archive.md"), dir.join("archive-pending.json"));
        let before = "## Ship\n- [ ] Important @id(1)\n";
        let after = "<!-- tinytasks-last-id 1 -->\n";
        // tasks.md was cut, archive.md never got the list, and then archive.md changed by hand.
        fs::write(&active, after).unwrap();
        fs::write(&archive, "edited elsewhere\n").unwrap();
        let pending = ArchiveMove { active: active.clone(), archive: archive.clone(), active_before: before.into(), active_after: after.into(), archive_before: "".into(), archive_after: before.into() };
        fs::write(&journal, serde_json::to_string(&pending).unwrap()).unwrap();
        assert!(recover_archive(&journal).is_err());
        let msg = set_aside_archive_at(&journal).unwrap();
        assert!(msg.contains("set aside"), "{msg}");
        assert!(!journal.exists());
        let kept: Vec<_> = fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("archive-pending-")).collect();
        assert_eq!(kept.len(), 1);
        assert!(read(&kept[0].path()).unwrap().contains("Important"));
        // Once nothing is stuck, there's nothing to set aside.
        assert_eq!(set_aside_archive_at(&journal).unwrap(), "There's no unfinished archive.");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn moving_a_subtask_moves_its_family() {
        let mut list = parse("## Engineering\n- [ ] Parent @id(1)\n- [ ] Child @id(2) @parent(1)\n\n## Marketing\n- [ ] Other @id(3)\n");
        assert!(list.update(2, Changes { chat: Some("Marketing"), ..Default::default() }));
        let list = parse(&list.render());
        assert_eq!(list.get(1).unwrap().chat, "Marketing");
        assert_eq!(list.get(2).unwrap().chat, "Marketing");
        assert_eq!(list.get(2).unwrap().parent_id, Some(1));
    }

    #[cfg(unix)]
    #[test]
    fn unwritable_archive_retains_the_journal_until_the_move_can_finish() {
        use std::os::unix::fs::PermissionsExt;
        let dir = archive_test_folder();
        let archive_dir = dir.join("archived");
        fs::create_dir(&archive_dir).unwrap();
        let (active, archive, journal) = (dir.join("tasks.md"), archive_dir.join("archive.md"), dir.join("pending.json"));
        let text = "## Ship\n- [ ] Important @id(1)\n";
        fs::write(&active, text).unwrap();
        fs::set_permissions(&archive_dir, fs::Permissions::from_mode(0o555)).unwrap();
        let result = archive_chat_files(&active, &archive, &journal, text, "Ship");
        fs::set_permissions(&archive_dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.is_err());
        assert!(journal.exists());
        assert_eq!(read(&active).unwrap(), text);
        recover_archive(&journal).unwrap();
        assert_eq!(read(&archive).unwrap(), text);
        assert_eq!(read(&active).unwrap(), "<!-- tinytasks-last-id 1 -->\n");
        assert!(!journal.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}

/// Complete discovery, including intentionally empty sections and old completed children.
pub fn list_inventory(list: &List) -> Vec<serde_json::Value> {
    let raw=list.render(); let sections=sections(&raw); let mut names=vec![String::new()];
    for s in &sections {if !names.contains(&s.name){names.push(s.name.clone());}}
    names.into_iter().map(|name|{
        let tasks:Vec<_>=list.tasks().filter(|t|t.chat==name).collect();
        let open=tasks.iter().filter(|t|t.done_at.is_none()).count();
        serde_json::json!({"name":name,"section_count":sections.iter().filter(|s|s.name==name).count(),"task_count":tasks.len(),"open_count":open,"completed_count":tasks.len()-open,"empty":tasks.is_empty()})
    }).collect()
}
fn empty_names(text:&str)->Result<Vec<String>,String>{
    // A broken checkbox must not let us archive apparent "notes" containing a task.
    let lines=split_lines(text);
    for (i,piece) in pieces(&lines){
        let trimmed=lines[i].trim_start();
        if matches!(piece,Piece::Text) && (trimmed.starts_with("- [")||trimmed.starts_with("* [")) && checkbox(lines[i]).is_none(){
            return Err("A task-like line needs correction before empty lists can be archived.".into());
        }
    }
    // Cleanup means no unfinished work, including children and duplicate sections.
    Ok(list_inventory(&parse(text)).iter().filter(|v|v["open_count"]==0&&v["name"]!="").filter_map(|v|v["name"].as_str().map(String::from)).collect())
}
pub fn empty_list_cleanup()->Result<serde_json::Value,String>{
    let (p,chosen)=location()?;let names=empty_names(&read_list(&p,chosen)?)?;
    Ok(serde_json::json!({"eligible_names":names,"eligible_count":names.len()}))
}
pub fn archive_empty_lists()->Result<serde_json::Value,String>{
    let _lock=lock()?;let journal=data_dir().join("archive-pending.json");recover_archive(&journal)?;
    let (p,chosen)=location()?;let text=read_list(&p,chosen)?;
    let p=if p.is_absolute(){p}else{std::env::current_dir().map_err(|e|e.to_string())?.join(p)};
    let archive=p.with_file_name("archive.md");
    let names=archive_empty_list_files(&p,&archive,&journal,&text)?;
    Ok(serde_json::json!({"archived_names":names,"archived_count":names.len(),"archive_path":archive}))
}
fn archive_empty_list_files(p:&Path,archive:&Path,journal:&Path,text:&str)->Result<Vec<String>,String>{
    let names=empty_names(text)?;
    if same_file(&p,&archive){return Err("Active file cannot be archive.md".into());}
    if !names.is_empty(){
        let (active_after,removed)=cut_sections(text,|n|names.iter().any(|x|x==n))?;
        let archive_before=read(&archive)?;let mut archive_after=archive_before.clone();
        if !archive_after.is_empty(){if !archive_after.ends_with('\n'){archive_after.push('\n');}archive_after.push('\n');}
        archive_after.push_str(&removed);
        let active_after=reconcile_removed(&keep_id_mark_text(text,active_after))?;
        let archive_after=archive_sources(text,&removed,&archive_after)?;
        let pending=ArchiveMove{active:p.into(),archive:archive.into(),active_before:text.into(),active_after,archive_before,archive_after};
        write(&journal,&serde_json::to_string(&pending).map_err(|e|e.to_string())?)?;recover_archive(&journal)?;
    }
    Ok(names)
}
fn reconcile_removed(text:&str)->Result<String,String>{
    let mut list=parse(text);let before=list.agent_metadata()?.map(String::from);
    crate::questions::reconcile(&mut list)?;
    let after=list.agent_metadata()?.map(String::from);
    if before==after{return Ok(text.into());}
    let Some(after)=after else{return Ok(text.into())};
    let mut out=String::new();
    for line in text.split_inclusive('\n'){
        if line.starts_with("<!-- tinytasks-agent-state "){
            out.push_str(&format!("<!-- tinytasks-agent-state {after} -->{}",if line.ends_with("\r\n"){"\r\n"}else{"\n"}));
        }else{out.push_str(line);}
    }Ok(out)
}

fn archive_sources(active: &str, removed: &str, archive: &str) -> Result<String,String> {
    let source=crate::agent_state::load(&parse(active))?;
    let uids:Vec<_>=parse(removed).tasks().filter_map(|t|t.uid.clone()).collect();
    if uids.iter().all(|uid|source["task_sources"][uid].is_null()){return Ok(archive.into());}
    let mut archived=parse(archive);let mut state=crate::agent_state::initialized(&archived)?;
    for uid in uids {
        let origin=&source["task_sources"][&uid];if origin.is_null(){continue;}
        if !state["task_sources"][&uid].is_null() && state["task_sources"][&uid]!=*origin{return Err("Conflicting source identity in archive".into());}
        state["task_sources"][&uid]=origin.clone();
    }
    crate::agent_state::save(&mut archived,&state)?;
    let encoded=archived.agent_metadata()?.unwrap();
    let nl=if archive.contains("\r\n"){"\r\n"}else{"\n"};
    let metadata=format!("<!-- tinytasks-agent-state {encoded} -->{nl}");
    if parse(archive).agent_metadata()?.is_none(){return Ok(format!("{metadata}{archive}"));}
    Ok(archive.split_inclusive('\n').map(|line|if line.starts_with("<!-- tinytasks-agent-state "){metadata.as_str()}else{line}).collect())
}

#[cfg(test)]
mod hygiene_tests {
    use super::*;
    #[test]
    fn cleanup_includes_completed_history_but_preserves_all_unfinished_work() {
        let text="Personal notes\n## Empty\nNotes\n## History\n- [x] Old @id(1) @done(2000-01-01 12:00)\n## Duplicate\nnotes\n## Duplicate\n- [ ] Real @id(2)\n## Examples\n```md\n  - [ ] fake task\n## fake heading\n```\n";
        assert_eq!(empty_names(text).unwrap(),vec!["Empty","History","Examples"]);
        let families="- [x] Personal @id(1)\n## Done\n- [x] Parent @id(2)\n- [x] Child @id(3) @parent(2)\n## Mixed\n- [x] Parent @id(4)\n- [ ] Child @id(5) @parent(4)\n## Duplicate\n- [x] Done @id(6)\n## Duplicate\n- [ ] Open @id(7)\n## Child only\n- [ ] Orphan @id(8) @parent(999)\n";
        assert_eq!(empty_names(families).unwrap(),vec!["Done"]);
        assert!(empty_names("## Unsafe\n  - [ ] Maybe a task\n").is_err());
        assert!(empty_names("## Unsafe\n- [z] malformed\n").is_err());
    }
    #[test]
    fn cleanup_moves_completed_sections_with_sources_and_preserves_active_bytes() {
        let dir=std::env::temp_dir().join(format!("tinytasks-cleanup-{}",uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let (active,archive,journal)=(dir.join("tasks.md"),dir.join("archive.md"),dir.join("pending.json"));
        let mut list=parse("Personal notes\r\n## Done\r\n- [x] Old @id(1) @done(2000-01-01 12:00) @custom(keep)\r\n  Details\r\n## Keep\r\n- [ ] Work @id(2)\r\n## Empty\r\nNotes to keep\r\n## Done\r\nMore notes\r\n");
        let uid=list.assign_uid(1).unwrap();let mut state=crate::agent_state::initialized(&list).unwrap();
        state["task_sources"][&uid]=serde_json::json!({"client_id":"test","conversation_id":"chat"});
        crate::agent_state::save(&mut list,&state).unwrap();let text=list.render();
        let (without_done,done)=split_chat(&text,"Done").unwrap();
        let (expected_active,empty)=split_chat(&without_done,"Empty").unwrap();
        fs::write(&active,&text).unwrap();fs::write(&archive,"Existing archive\n").unwrap();
        assert_eq!(archive_empty_list_files(&active,&archive,&journal,&text).unwrap(),vec!["Done","Empty"]);
        assert_eq!(read(&active).unwrap(),expected_active);
        let archived=read(&archive).unwrap();
        for section in sections(&done){assert!(archived.contains(&done[section.start..section.end]));}
        assert!(archived.contains(&empty));assert!(archived.contains("Existing archive\n"));
        assert_eq!(crate::agent_state::load(&parse(&archived)).unwrap()["task_sources"][&uid],state["task_sources"][&uid]);
        assert!(!journal.exists());
        assert!(archive_empty_list_files(&active,&archive,&journal,&expected_active).unwrap().is_empty());
        assert_eq!(read(&archive).unwrap(),archived);
        // A list gaining unfinished work after preview must stay active.
        assert_eq!(empty_names("## Race\n- [x] Done @id(3)\n").unwrap(),vec!["Race"]);
        let changed="## Race\n- [x] Done @id(3)\n- [ ] New @id(4)\n";
        fs::write(&active,changed).unwrap();
        assert!(archive_empty_list_files(&active,&archive,&journal,changed).unwrap().is_empty());
        assert_eq!(read(&active).unwrap(),changed);assert_eq!(read(&archive).unwrap(),archived);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn archive_preserves_raw_tasks_and_copies_source() {
        let mut list=parse("## Work\n- [ ] Real @id(1)\n  Notes\n");
        let uid=list.assign_uid(1).unwrap();let mut state=crate::agent_state::initialized(&list).unwrap();
        state["task_sources"][&uid]=serde_json::json!({"client_id":"test","conversation_id":"chat"});
        crate::agent_state::save(&mut list,&state).unwrap();let text=list.render();
        let (_,removed)=split_chat(&text,"Work").unwrap();let archived=archive_sources(&text,&removed,&removed).unwrap();
        assert!(archived.ends_with(&removed));
        assert_eq!(crate::agent_state::load(&parse(&archived)).unwrap()["task_sources"][&uid],state["task_sources"][&uid]);
    }
}
