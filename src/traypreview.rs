//! A small preview of My Desk or Today from the tray. On macOS and Windows it opens while the
//! pointer rests on the tray icon and closes shortly after the pointer leaves both the icon
//! and the preview. Linux trays report no hover, so there the same tasks are listed at the
//! top of the tray menu. Which list (or none) is chosen from the tray's right-click menu and
//! saved per computer in `~/.tinytasks/tray-preview`.
//!
//! Windows doesn't always say when the pointer leaves the tray icon: the tray only reports
//! moves, and a pointer that rests on the icon and then leaves in one step never sends a leave.
//! So on Windows, while the pointer is on the icon or the preview is open, the cursor is also
//! checked a few times a second, and the preview closes once it's away from both.

use crate::store::{self, List};
use serde::Serialize;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub const LABEL: &str = "tray-preview";
/// The most tasks the preview lists; the rest are counted as "N more".
const ROWS: usize = 8;
const WIDTH: f64 = 280.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode { Desk, Today, Off }

impl Mode {
    pub fn id(self) -> &'static str {
        match self { Mode::Desk => "desk", Mode::Today => "today", Mode::Off => "off" }
    }
    fn parse(s: &str) -> Option<Mode> {
        match s.trim() { "desk" => Some(Mode::Desk), "today" => Some(Mode::Today), "off" => Some(Mode::Off), _ => None }
    }
    pub fn all() -> [Mode; 3] { [Mode::Desk, Mode::Today, Mode::Off] }
}

fn mode_file() -> std::path::PathBuf {
    store::data_dir().join("tray-preview")
}

/// My Desk unless the user picked another from the tray menu.
pub fn mode() -> Mode {
    std::fs::read_to_string(mode_file()).ok().and_then(|s| Mode::parse(&s)).unwrap_or(Mode::Desk)
}

pub fn save_mode(mode: Mode) {
    let file = mode_file();
    if let Some(dir) = file.parent() { let _ = std::fs::create_dir_all(dir); }
    let _ = std::fs::write(file, mode.id());
}

/// Whether hovering the tray icon opens the preview here (so the tooltip should stay out of its way).
pub fn hovers() -> bool {
    cfg!(any(windows, target_os = "macos")) && mode() != Mode::Off
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Row {
    pub id: i64,
    pub title: String,
    /// My Desk's planned start, `HH:MM`.
    pub time: Option<String>,
    /// Due before today.
    pub late: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct Preview {
    pub view: &'static str,
    pub name: &'static str,
    pub empty: &'static str,
    pub rows: Vec<Row>,
    pub more: usize,
}

/// The tasks to preview, in the order the main window lists them.
pub fn preview(list: &List, mode: Mode) -> Preview {
    let today = store::today();
    let open: Vec<&store::Task> = {
        let mut v: Vec<&store::Task> = list.tasks().filter(|t| t.done_at.is_none()).collect();
        v.sort_by_key(|t| t.manual_order.unwrap_or(i64::MAX));
        v
    };
    let late = |t: &store::Task| t.due.as_deref().is_some_and(|d| d < today.as_str());
    let row = |t: &store::Task, time: Option<String>| Row { id: t.id, title: t.title.clone(), time, late: late(t) };
    let (view, name, empty, rows): (_, _, _, Vec<Row>) = match mode {
        Mode::Today => ("today", "Today", "Nothing due today.",
            open.iter().filter(|t| t.due.as_deref().is_some_and(|d| d <= today.as_str())).map(|t| row(t, None)).collect()),
        _ => {
            // The accepted desk's order and times; anything else marked for the desk after it.
            let items = crate::desk::snapshot(list).map(|s| s.items).unwrap_or_default();
            let mut rows: Vec<Row> = items.iter()
                .filter_map(|i| open.iter().find(|t| t.id == i.id).map(|t| row(t, i.start.clone())))
                .collect();
            for t in open.iter().filter(|t| t.mydesk) {
                if !rows.iter().any(|r| r.id == t.id) { rows.push(row(t, None)); }
            }
            ("desk", "My Desk", "Nothing on your desk.", rows)
        }
    };
    let more = rows.len().saturating_sub(ROWS);
    Preview { view, name, empty, rows: rows.into_iter().take(ROWS).collect(), more }
}

/// The preview's height for its rows, matching ui/tray-preview.html.
fn height(p: &Preview) -> f64 {
    let body = if p.rows.is_empty() { 30.0 } else { p.rows.len() as f64 * 28.0 };
    40.0 + body + if p.more > 0 { 26.0 } else { 0.0 } + 10.0
}

struct Hover {
    icon: bool,
    window: bool,
    /// Bumped by every enter and leave, so a delayed show or hide only runs if nothing moved since.
    turn: u64,
    /// The tray icon's rectangle, physical pixels.
    rect: Option<(f64, f64, f64, f64)>,
}

static HOVER: Mutex<Hover> = Mutex::new(Hover { icon: false, window: false, turn: 0, rect: None });

fn later(app: &AppHandle, wait: u64, run: impl FnOnce(&AppHandle, u64) + Send + 'static) {
    let turn = HOVER.lock().map(|h| h.turn).unwrap_or(0);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(wait));
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || run(&handle, turn));
    });
}

fn still(turn: u64) -> bool {
    HOVER.lock().map(|h| h.turn == turn).unwrap_or(false)
}

/// The pointer came onto the tray icon, or moved over it.
pub fn enter(app: &AppHandle, rect: (f64, f64, f64, f64)) {
    if !hovers() { return; }
    let Ok(mut h) = HOVER.lock() else { return };
    h.rect = Some(rect);
    // Already on it: a move, which shouldn't hold back a preview that's about to open.
    if h.icon { return; }
    h.icon = true;
    h.turn += 1;
    drop(h);
    later(app, 350, |app, turn| { if still(turn) { show(app); } });
    watch(app);
}

/// The pointer left the tray icon.
pub fn leave(app: &AppHandle) {
    if let Ok(mut h) = HOVER.lock() { h.icon = false; h.turn += 1; }
    hide_later(app);
}

fn hide_later(app: &AppHandle) {
    later(app, 300, |app, turn| {
        let away = HOVER.lock().map(|h| !h.icon && !h.window).unwrap_or(true);
        if still(turn) && away { hide(app); }
    });
}

/// Checks where the cursor is every 100ms while the pointer is on the icon or the preview is
/// open, standing in for the leave Windows sometimes doesn't send. Elsewhere the tray's own
/// enter and leave are enough.
fn watch(app: &AppHandle) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static WATCHING: AtomicBool = AtomicBool::new(false);
    if !cfg!(windows) || WATCHING.swap(true, Ordering::SeqCst) { return; }
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(100));
            let (tx, rx) = std::sync::mpsc::channel();
            let handle = app.clone();
            if app.run_on_main_thread(move || { let _ = tx.send(check(&handle)); }).is_err() { break; }
            if !rx.recv().unwrap_or(false) { break; }
        }
        WATCHING.store(false, Ordering::SeqCst);
    });
}

/// Whether a point lies in a rectangle grown by `margin` on every side.
fn within((px, py): (f64, f64), (x, y, w, h): (f64, f64, f64, f64), margin: f64) -> bool {
    px >= x - margin && px < x + w + margin && py >= y - margin && py < y + h + margin
}

/// One look at the cursor: closes the preview once the pointer is away from the icon and the
/// preview. Returns whether to keep watching.
fn check(app: &AppHandle) -> bool {
    let Ok(cursor) = app.cursor_position() else { return false };
    let cursor = (cursor.x, cursor.y);
    let preview = app.get_webview_window(LABEL).filter(|w| w.is_visible().unwrap_or(false));
    let on_preview = preview.as_ref().is_some_and(|w| {
        let (Ok(pos), Ok(size)) = (w.outer_position(), w.outer_size()) else { return false };
        // The margin covers the gap between the icon and the preview.
        let margin = 10.0 * w.scale_factor().unwrap_or(1.0);
        within(cursor, (pos.x as f64, pos.y as f64, size.width as f64, size.height as f64), margin)
    });
    let Ok(mut h) = HOVER.lock() else { return false };
    let on_icon = h.rect.is_some_and(|r| within(cursor, r, 0.0));
    if on_icon || on_preview {
        // Back over one of them after a leave was seen: keep it open.
        if (on_icon && !h.icon) || (on_preview && !h.window) {
            h.icon |= on_icon;
            h.window |= on_preview;
            h.turn += 1;
        }
        return true;
    }
    if h.icon || h.window {
        h.icon = false;
        h.window = false;
        h.turn += 1;
        drop(h);
        hide_later(app);
        return true;
    }
    // Away from both and nothing left open: stop until the next enter.
    preview.is_some()
}

/// A click on the icon opens the window or the menu; the preview steps aside for either.
pub fn hide(app: &AppHandle) {
    if let Ok(mut h) = HOVER.lock() { h.turn += 1; h.window = false; }
    if let Some(w) = app.get_webview_window(LABEL) { let _ = w.hide(); }
}

fn show(app: &AppHandle) {
    let mode = mode();
    if mode == Mode::Off { return; }
    let Ok(list) = store::load() else { return };
    let data = preview(&list, mode);
    let Some((x, y, w, h)) = HOVER.lock().ok().and_then(|h| h.rect) else { return };
    let window = match app.get_webview_window(LABEL) {
        Some(window) => window,
        None => {
            let built = tauri::WebviewWindowBuilder::new(app, LABEL, tauri::WebviewUrl::App("tray-preview.html".into()))
                .title("TinyTasks")
                .inner_size(WIDTH, height(&data))
                .decorations(false)
                .resizable(false)
                .always_on_top(true)
                .skip_taskbar(true)
                .visible_on_all_workspaces(true)
                .focused(false)
                .focusable(false)
                .shadow(true)
                .visible(false)
                .build();
            match built { Ok(w) => w, Err(_) => return }
        }
    };
    // Beside the icon, toward the middle of the screen: above a bottom taskbar, below the
    // macOS menu bar, and kept inside the screen's usable area.
    let monitor = app.monitor_from_point(x + w / 2.0, y + h / 2.0).ok().flatten().or_else(|| app.primary_monitor().ok().flatten());
    let scale = monitor.as_ref().map(|m| m.scale_factor()).unwrap_or(1.0);
    let (pw, ph) = (WIDTH * scale, height(&data) * scale);
    let gap = 8.0 * scale;
    let (ax, ay, aw, ah) = monitor.as_ref().map(|m| {
        let a = m.work_area();
        (a.position.x as f64, a.position.y as f64, a.size.width as f64, a.size.height as f64)
    }).unwrap_or((0.0, 0.0, f64::MAX, f64::MAX));
    let mut px = x + w / 2.0 - pw / 2.0;
    let mut py = if y + h / 2.0 > ay + ah / 2.0 { y - ph - gap } else { y + h + gap };
    px = px.min(ax + aw - pw - gap).max(ax + gap);
    py = py.min(ay + ah - ph - gap).max(ay + gap);
    let _ = window.set_size(tauri::LogicalSize::new(WIDTH, height(&data)));
    let _ = window.set_position(tauri::PhysicalPosition::new(px.round() as i32, py.round() as i32));
    let _ = window.emit_to(LABEL, "tray-preview", data);
    let _ = window.show();
}

/// Tasks changed: refresh an open preview.
pub fn refresh(app: &AppHandle, list: &List) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    if !w.is_visible().unwrap_or(false) { return; }
    let mode = mode();
    if mode == Mode::Off { hide(app); return; }
    let data = preview(list, mode);
    let _ = w.set_size(tauri::LogicalSize::new(WIDTH, height(&data)));
    let _ = w.emit_to(LABEL, "tray-preview", data);
}

/// What the preview page shows when it first loads.
#[tauri::command]
pub fn tray_preview() -> Result<Preview, String> {
    Ok(preview(&store::load()?, match mode() { Mode::Off => Mode::Desk, m => m }))
}

/// The pointer moved onto or off the preview itself, which keeps it open.
#[tauri::command]
pub fn tray_preview_hover(app: AppHandle, inside: bool) {
    if let Ok(mut h) = HOVER.lock() { h.window = inside; h.turn += 1; }
    if !inside { hide_later(&app); }
}

/// A click on the preview opens the main window at the same view.
#[tauri::command]
pub fn tray_preview_open(app: AppHandle, view: String) {
    hide(&app);
    crate::app::show(&app);
    if matches!(view.as_str(), "desk" | "today") { let _ = app.emit_to("main", "menu", format!("view:{view}")); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn within_grows_by_margin() {
        let r = (100.0, 200.0, 24.0, 24.0);
        assert!(within((100.0, 200.0), r, 0.0));
        assert!(!within((124.0, 210.0), r, 0.0));
        assert!(within((130.0, 190.0), r, 10.0));
        assert!(!within((135.0, 210.0), r, 10.0));
    }

    #[test]
    fn modes_round_trip() {
        for m in Mode::all() { assert_eq!(Mode::parse(m.id()), Some(m)); }
        assert_eq!(Mode::parse("nonsense"), None);
    }

    #[test]
    fn previews_desk_and_today() {
        let today = store::today();
        let list = store::parse(&format!(
            "- [ ] Due today @due({today}) @id(1)\n- [ ] Late one @due(2000-01-01) @id(2)\n- [ ] Someday @due(2999-01-01) @mydesk({today}) @id(3)\n- [x] Done @due({today}) @id(4)\n"));
        let t = preview(&list, Mode::Today);
        assert_eq!(t.rows.iter().map(|r| r.id).collect::<Vec<_>>(), vec![1, 2]);
        assert!(t.rows[1].late && !t.rows[0].late);
        let d = preview(&list, Mode::Desk);
        assert_eq!(d.rows.iter().map(|r| r.id).collect::<Vec<_>>(), vec![3]);
        assert_eq!((d.name, d.more), ("My Desk", 0));
    }

    #[test]
    fn caps_rows_and_counts_the_rest() {
        let today = store::today();
        let text: String = (1..=11).map(|i| format!("- [ ] T{i} @due({today}) @id({i})\n")).collect();
        let p = preview(&store::parse(&text), Mode::Today);
        assert_eq!((p.rows.len(), p.more), (ROWS, 3));
    }

    #[test]
    fn height_grows_with_rows_and_more() {
        let p = |n: usize, more| Preview { view: "desk", name: "My Desk", empty: "", more,
            rows: (0..n).map(|i| Row { id: i as i64, title: "t".into(), time: None, late: false }).collect() };
        assert!(height(&p(3, 0)) > height(&p(1, 0)));
        assert!(height(&p(8, 4)) > height(&p(8, 0)));
        assert!(height(&p(0, 0)) > 40.0);
    }
}
