//! The desktop window + tray icon. Watches the task file for changes (from agents, or from
//! another computer through a synced folder), pops a notification, keeps the tray count current.

use crate::store::{self, Task};
use crate::{desk, launch, notify, stickies, trayicon, traypreview};
use std::collections::HashSet;
use std::time::Duration;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_dialog::DialogExt;

type Res<T> = Result<T, String>;

static QUIT_FLUSHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn run(background: bool) {
    notify::init_process();
    // Decided before anything can create the task file.
    let welcome = first_start();

    let builder = tauri::Builder::default()
        // Must be first: a second launch just focuses the running app (or does nothing
        // when the MCP server launches us with --background).
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            // An agent asking for a quiet launch (flag or marker) mustn't pop the window up.
            if launch::quiet_requested() {
                launch::clear_quiet_request();
            } else if !args.iter().any(|a| a == "--background") {
                show(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Hovering the header's own maximize button opens Windows 11's snap layouts, as with a
        // system title bar. It does nothing on macOS, Linux or Windows 10.
        .plugin(tauri_plugin_snap_layout::init().button_id("win-max").build());
    #[cfg(not(windows))]
    let builder = builder.plugin(tauri_plugin_notification::init());

    builder
        .invoke_handler(tauri::generate_handler![
            get_show_tray, set_show_tray, crate::startup::get_open_at_start, crate::startup::set_open_at_start,
            get_empty_list_cleanup, archive_empty_lists, get_task_questions, submit_question_response,
            list, add_task, edit_task, set_done, set_priority, set_color, set_due, set_desk, delete_task, open_link, open_detail_link, open_note,
            location, pick_folder, open_file, list_note, add_subtask, set_subtask_mode, reorder_subtasks, reorder_tasks, close_note, open_about_link, star_card_due, star_card_close, crate::selfupdate::install_update, crate::otherapps::other_apps, crate::otherapps::open_other_app,
            open_settings, close_settings, open_basics, close_basics, list_chats, create_list, rename_list, archive_list, delete_list,
            ensure_sidebar_visible, app_info, check_for_updates, get_desk, review_desk, edit_desk_time, add_to_desk, set_work_hours, desk_haptic,
            crate::menu::sync_menu, crate::menu::show_app_menu, crate::menu::quit_app,
            new_sticky, stickies::open_sticky_notes, crate::clipboard::copy_rich,
            crate::arrange::sticky_paths, crate::arrange::arrange_stickies, crate::arrange::set_stickies_visible, crate::arrange::stickies_hidden, crate::arrange::collapse_note,
            crate::stacks::stack_state, crate::stacks::drag_start, crate::stacks::drag_to, crate::stacks::drag_end, crate::stacks::drag_has_target, crate::stacks::stack_front, crate::stacks::unstack,
            crate::appicon::set_app_icon, traypreview::tray_preview, traypreview::tray_preview_hover, traypreview::tray_preview_open, crate::assistants::ai_access, crate::assistants::set_ai_access, crate::assistants::set_assistant,
            open_welcome, close_welcome, quit_flushed, merge_text, flush_done, archive_problem, set_aside_archive
        ])
        .setup(move |app| {
            launch::clear_quiet_request();
            launch::heartbeat();
            let identity_just_registered = notify::init(app.handle());
            crate::layers::init(app.handle());
            crate::appicon::init(app.handle());
            crate::menu::install(app.handle())?;
            // Windows and Linux: the header is the title bar, with its own window buttons.
            #[cfg(not(target_os = "macos"))]
            if let Some(w) = app.get_webview_window("main") { let _ = w.set_decorations(false); }
            // Which list the tray previews (on hover; in the menu itself on Linux).
            let previews: Vec<CheckMenuItem<tauri::Wry>> = traypreview::Mode::all().iter().map(|m| {
                let text = match m { traypreview::Mode::Desk => "My Desk", traypreview::Mode::Today => "Today", traypreview::Mode::Off => "Off" };
                CheckMenuItem::with_id(app, format!("tray-preview-{}", m.id()), text, true, traypreview::mode() == *m, None::<&str>)
            }).collect::<tauri::Result<_>>()?;
            let preview_menu = Submenu::with_id(app, "tray-preview", "Preview", true)?;
            for item in &previews { preview_menu.append(item)?; }
            let menu = Menu::with_items(
                app,
                &[
                    &MenuItem::with_id(app, "show", "Show TinyTasks", true, None::<&str>)?,
                    &preview_menu,
                    &PredefinedMenuItem::separator(app)?,
                    &MenuItem::with_id(app, "stickies-copy", "Copy all sticky notes", true, None::<&str>)?,
                    &MenuItem::with_id(app, "stickies-arrange", "Arrange sticky notes", true, None::<&str>)?,
                    &MenuItem::with_id(app, "stickies-toggle", "Hide or show sticky notes", true, None::<&str>)?,
                    &PredefinedMenuItem::separator(app)?,
                    &MenuItem::with_id(app, "tray-quit", "Quit TinyTasks", true, None::<&str>)?,
                ],
            )?;
            app.manage(TrayMenu { menu: menu.clone(), previews, rows: std::sync::Mutex::new(Vec::new()) });
            TrayIconBuilder::with_id("main")
                .icon(badge(0))
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, e| match e.id.as_ref() {
                    "show" => show(app),
                    "tray-quit" => app.exit(0),
                    id if id.starts_with("tray-preview-") => {
                        if let Some(mode) = traypreview::Mode::all().into_iter().find(|m| id == format!("tray-preview-{}", m.id())) {
                            traypreview::save_mode(mode);
                            refresh_badge(app);
                        }
                    }
                    id if id.starts_with("tray-row-") => {
                        show(app);
                        let _ = app.emit_to("main", "menu", format!("view:{}", traypreview::mode().id()));
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, e| match e {
                    TrayIconEvent::Click { button, button_state: MouseButtonState::Up, .. } => {
                        traypreview::hide(tray.app_handle());
                        if button == MouseButton::Left { show(tray.app_handle()); }
                    }
                    // Windows can miss an enter after a leave it never sent, so a move counts too.
                    TrayIconEvent::Enter { rect, .. } | TrayIconEvent::Move { rect, .. } => {
                        let scale = tray.app_handle().primary_monitor().ok().flatten().map(|m| m.scale_factor()).unwrap_or(1.0);
                        let p = rect.position.to_physical::<f64>(scale);
                        let s = rect.size.to_physical::<f64>(scale);
                        traypreview::enter(tray.app_handle(), (p.x, p.y, s.width, s.height));
                    }
                    TrayIconEvent::Leave { .. } => traypreview::leave(tray.app_handle()),
                    _ => {}
                })
                .build(app)?;
            if !tray_wanted() { set_tray(app.handle(), false); }

            // Settings can start TinyTasks without the main window, for using it as sticky notes only.
            let start_hidden = crate::startup::start_hidden();
            if !background {
                if !start_hidden { show(app.handle()); }
                if welcome { let _ = welcome_window(app.handle()); }
            }
            // Bring back the sticky notes that were open when TinyTasks last quit. If the task
            // file can't be read yet (a cloud drive still mounting), the watcher does it later.
            let restored = restore_stickies(app.handle());
            // Never start with nothing to show and no tray icon to come back from: that looks like
            // TinyTasks didn't open. macOS always has the Dock.
            if !background && start_hidden && !cfg!(target_os = "macos")
                && !tray_wanted() && !crate::arrange::any_visible(app.handle()) {
                show(app.handle());
            }
            watch(app.handle().clone(), identity_just_registered, restored);
            crate::agent_stickies::serve(app.handle().clone());
            Ok(())
        })
        .on_window_event(|window, event| {
            let quitting = QUIT_FLUSHED.load(std::sync::atomic::Ordering::SeqCst);
            let sticky = stickies::is_sticky(window.label());
            let this = || window.app_handle().get_webview_window(window.label());
            match event {
                // Closing the window just tucks it away; quit from the tray menu.
                WindowEvent::CloseRequested { api, .. } if window.label() == "main" => {
                    api.prevent_close();
                    let _ = window.hide();
                }
                // Closing a sticky note (X, Cmd+W, Alt+F4) means it shouldn't come back after a
                // restart. Quitting keeps them, like Windows Sticky Notes. An open title or
                // details box saves first; if it can't, the note stays unless the user chooses
                // to close it anyway.
                WindowEvent::CloseRequested { api, .. } if sticky && !quitting => {
                    api.prevent_close();
                    let app = window.app_handle().clone();
                    let label = window.label().to_string();
                    std::thread::spawn(move || {
                        let failed = flush_windows(&app, std::slice::from_ref(&label));
                        if !failed.is_empty() && !confirm_unsaved(&app, &label, "This sticky note has an edit that isn't saved. Close it anyway and lose it?", "Close anyway") { return; }
                        if let Some(w) = app.get_webview_window(&label) {
                            stickies::forget_window(&w);
                            let _ = w.destroy();
                        }
                    });
                }
                WindowEvent::Moved(_) | WindowEvent::Resized(_) if sticky && !quitting => {
                    if let Some(w) = this() { stickies::remember(&w); }
                }
                WindowEvent::Destroyed if sticky => {
                    quit_window_gone(window.label());
                    stickies::closed(window.label());
                    stickies::changed(window.app_handle());
                }
                WindowEvent::Destroyed => quit_window_gone(window.label()),
                WindowEvent::Focused(true) => crate::layers::focused(window.app_handle(), window.label()),
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building TinyTasks")
        .run(|_app, event| match event {
            // Before quitting (tray, menu, Cmd+Q), give every window a moment to save what was
            // typed but not yet saved, such as a task title still being edited.
            tauri::RunEvent::ExitRequested { api, .. } if !QUIT_FLUSHED.swap(true, std::sync::atomic::Ordering::SeqCst) => {
                api.prevent_exit();
                flush_then_quit(_app.clone());
            }
            // However we exit (tray, Cmd+Q, logoff), tell agents we're gone so they relaunch us.
            tauri::RunEvent::Exit => launch::stopped(),
            #[cfg(target_os = "macos")]
            tauri::RunEvent::Reopen { .. } => show(_app),
            _ => {}
        });
}

/// Windows that may hold unsaved typing, and haven't yet said they saved it, while quitting.
static QUIT_WAITING: std::sync::Mutex<Option<QuitWait>> = std::sync::Mutex::new(None);

#[derive(Default)]
struct QuitWait { waiting: HashSet<String>, failed: Option<String> }

/// Before quitting (tray, menu, Cmd+Q), every task window saves what was typed but not yet saved,
/// such as a title still being edited, and says whether it could. Quitting waits for all of them.
/// If one couldn't save, the quit stops and that window comes forward with its text still in it.
/// A window that never answers (hung) doesn't keep TinyTasks open forever.
fn flush_then_quit(app: AppHandle) {
    std::thread::spawn(move || match flush_all(&app, ("A TinyTasks window didn't confirm that its edits are saved. Quit anyway?", "Quit anyway")) {
        Ok(()) => app.exit(0),
        // Stay open: the next quit asks every window again.
        Err(_) => QUIT_FLUSHED.store(false, std::sync::atomic::Ordering::SeqCst),
    });
}

/// Asks every task window to save what was typed and waits for their answers. If one couldn't
/// save, that window comes forward with its text still in it and this returns its label. Not on
/// the main thread: the answers arrive there.
fn flush_all(app: &AppHandle, unanswered: (&str, &str)) -> Result<(), String> {
    let waiting: HashSet<String> = app.webview_windows().into_keys().filter(|l| l == "main" || stickies::is_sticky(l)).collect();
    if let Ok(mut q) = QUIT_WAITING.lock() { *q = Some(QuitWait { waiting, failed: None }); }
    let _ = app.emit("flush-before-quit", ());
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    loop {
        std::thread::sleep(Duration::from_millis(50));
        let state = QUIT_WAITING.lock().ok().and_then(|q| q.as_ref().map(|w| (w.waiting.is_empty(), w.failed.clone())));
        let Some((done, failed)) = state else { return Ok(()) };
        if let Some(label) = failed {
            if let Ok(mut q) = QUIT_WAITING.lock() { *q = None; }
            if let Some(w) = app.get_webview_window(&label) {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
            return Err(label);
        }
        if done { break; }
        if std::time::Instant::now() >= deadline {
            // A window that never answered may still hold typing: don't go on over it unasked.
            if let Ok(mut q) = QUIT_WAITING.lock() { *q = None; }
            let label = state_waiting_label(app);
            if !confirm_unsaved(app, &label, unanswered.0, unanswered.1) { return Err(label); }
            return Ok(());
        }
    }
    if let Ok(mut q) = QUIT_WAITING.lock() { *q = None; }
    Ok(())
}

/// Before installing an update: every window saves what was typed, and the quit that follows
/// doesn't ask again. Not on the main thread. If something can't be saved, nothing is installed.
pub fn save_before_update(app: &AppHandle) -> Res<()> {
    flush_all(app, ("A TinyTasks window didn't confirm that its edits are saved. Update anyway?", "Update anyway"))
        .map_err(|_| "Some typing couldn't be saved, so TinyTasks didn't update. Save it and try again.".to_string())?;
    QUIT_FLUSHED.store(true, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// The update didn't install after all: quitting asks windows to save again.
pub fn update_cancelled() {
    QUIT_FLUSHED.store(false, std::sync::atomic::Ordering::SeqCst);
}

/// The main window, or failing that any task window, to show beside a question while quitting.
fn state_waiting_label(app: &AppHandle) -> String {
    if app.get_webview_window("main").is_some() { return "main".into(); }
    app.webview_windows().into_keys().find(|l| stickies::is_sticky(l)).unwrap_or_default()
}

/// Asks the given windows to save anything typed and waits for their answers. Returns the
/// windows that couldn't (or didn't answer in time, which counts the same). Not on the main thread.
fn flush_windows(app: &AppHandle, labels: &[String]) -> Vec<String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = std::sync::mpsc::channel();
    if let Ok(mut f) = FLUSHES.lock() { f.get_or_insert_with(Default::default).insert(id, tx); }
    for label in labels { let _ = app.emit_to(label.as_str(), "flush-request", id); }
    let mut pending: HashSet<String> = labels.iter().filter(|l| app.get_webview_window(l).is_some()).cloned().collect();
    let mut failed = Vec::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while !pending.is_empty() {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        match rx.recv_timeout(left) {
            Ok((label, ok)) => { if pending.remove(&label) && !ok { failed.push(label); } }
            Err(_) => break,
        }
    }
    if let Ok(mut f) = FLUSHES.lock() { if let Some(m) = f.as_mut() { m.remove(&id); } }
    failed.extend(pending);
    failed
}

type FlushReplies = std::collections::HashMap<u64, std::sync::mpsc::Sender<(String, bool)>>;
static FLUSHES: std::sync::Mutex<Option<FlushReplies>> = std::sync::Mutex::new(None);

/// A window's answer to `flush-request`: whether everything typed in it is saved.
#[tauri::command]
fn flush_done(window: tauri::WebviewWindow, id: u64, ok: bool) {
    if let Ok(f) = FLUSHES.lock() {
        if let Some(tx) = f.as_ref().and_then(|m| m.get(&id)) { let _ = tx.send((window.label().to_string(), ok)); }
    }
}

/// Brings `label`'s window forward and asks before a step that would throw away its unsaved
/// edit. Not on the main thread.
fn confirm_unsaved(app: &AppHandle, label: &str, message: &str, go: &str) -> bool {
    use tauri_plugin_dialog::{MessageDialogButtons, MessageDialogKind};
    if let Some(w) = app.get_webview_window(label) { let _ = w.show(); let _ = w.set_focus(); }
    app.dialog().message(message).title("An edit isn't saved").kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(go.to_string(), "Cancel".to_string()))
        .blocking_show()
}

/// A window that closed while quitting has nothing left to save.
fn quit_window_gone(label: &str) {
    if let Ok(mut q) = QUIT_WAITING.lock() {
        if let Some(wait) = q.as_mut() { wait.waiting.remove(label); }
    }
}

/// A window's answer to `flush-before-quit`: whether everything typed in it is saved.
#[tauri::command]
fn quit_flushed(window: tauri::WebviewWindow, saved: bool) {
    if let Ok(mut q) = QUIT_WAITING.lock() {
        if let Some(wait) = q.as_mut() {
            wait.waiting.remove(window.label());
            if !saved && wait.failed.is_none() { wait.failed = Some(window.label().to_string()); }
        }
    }
}

pub fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// The tray icon can be turned off in Settings. Saved per computer as a marker file in
/// `~/.tinytasks`, since the tray is built before any window could tell us.
fn tray_off_file() -> std::path::PathBuf {
    store::data_dir().join("tray-off")
}

fn tray_wanted() -> bool {
    !tray_off_file().exists()
}

fn set_tray(app: &AppHandle, on: bool) {
    if let Some(tray) = app.tray_by_id("main") { let _ = tray.set_visible(on); }
}

#[tauri::command]
fn get_show_tray() -> bool {
    tray_wanted()
}

/// With the tray off, the window still comes back by opening TinyTasks again (the second
/// launch focuses this one), from the Dock on macOS, or by clicking a notification.
#[tauri::command]
fn set_show_tray(app: AppHandle, on: bool) -> Res<()> {
    let file = tray_off_file();
    if on {
        if file.exists() { std::fs::remove_file(&file).map_err(|e| e.to_string())?; }
    } else {
        std::fs::write(&file, b"").map_err(|e| e.to_string())?;
    }
    set_tray(&app, on);
    Ok(())
}

fn badge(count: usize) -> Image<'static> {
    let (rgba, w, h) = trayicon::render(count);
    Image::new_owned(rgba, w, h)
}

/// Redraw the tray after a theme change (its sticky follows the theme).
pub fn refresh_badge(app: &AppHandle) {
    if let Ok(list) = store::load() { update_badge(app, &list); }
}

/// The tray's menu, kept so its Preview checks and (on Linux) its task rows can change.
struct TrayMenu {
    menu: Menu<tauri::Wry>,
    previews: Vec<CheckMenuItem<tauri::Wry>>,
    rows: std::sync::Mutex<Vec<tauri::menu::MenuItemKind<tauri::Wry>>>,
}

/// Refresh the tray icon, tooltip, preview and window title with the open count.
fn update_badge(app: &AppHandle, list: &store::List) {
    let n = list.open_count();
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_icon(Some(badge(n)));
        let tip = match n {
            0 => "TinyTasks — all clear".to_string(),
            1 => "TinyTasks — 1 thing to do".to_string(),
            n => format!("TinyTasks — {n} things to do"),
        };
        // Hovering opens the preview instead, which says the same and more.
        let _ = tray.set_tooltip(if traypreview::hovers() { None } else { Some(tip) });
    }
    update_tray_menu(app, list);
    traypreview::refresh(app, list);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_title(&if n > 0 { format!("TinyTasks ({n})") } else { "TinyTasks".into() });
    }
}

/// Ticks the chosen Preview list. On Linux, whose trays can't report hover, the tasks
/// themselves go at the top of the menu.
fn update_tray_menu(app: &AppHandle, list: &store::List) {
    let Some(state) = app.try_state::<TrayMenu>() else { return };
    let mode = traypreview::mode();
    for (item, m) in state.previews.iter().zip(traypreview::Mode::all()) { let _ = item.set_checked(m == mode); }
    if !cfg!(target_os = "linux") { return; }
    let Ok(mut rows) = state.rows.lock() else { return };
    for row in rows.drain(..) { let _ = state.menu.remove(&row); }
    if mode == traypreview::Mode::Off { return; }
    let p = traypreview::preview(list, mode);
    let mut lines: Vec<String> = p.rows.iter().map(|r| {
        let title: String = if r.title.chars().count() > 48 { r.title.chars().take(47).chain(['…']).collect() } else { r.title.clone() };
        match &r.time { Some(t) => format!("{t}  {title}"), None => title }
    }).collect();
    if lines.is_empty() { lines.push(p.empty.to_string()); }
    if p.more > 0 { lines.push(format!("{} more", p.more)); }
    let mut items: Vec<tauri::menu::MenuItemKind<tauri::Wry>> = Vec::new();
    if let Ok(head) = MenuItem::with_id(app, "tray-row-head", p.name, false, None::<&str>) { items.push(head.kind()); }
    for (i, line) in lines.iter().enumerate() {
        if let Ok(item) = MenuItem::with_id(app, format!("tray-row-{i}"), line, !p.rows.is_empty(), None::<&str>) { items.push(item.kind()); }
    }
    if let Ok(sep) = PredefinedMenuItem::separator(app) { items.push(sep.kind()); }
    for (i, item) in items.iter().enumerate() {
        if state.menu.insert(item, i).is_ok() { rows.push(item.clone()); }
    }
}

/// Background thread: polls the file's size and modified time (cheap, and works for synced
/// and network drives where change notifications don't), and reacts when they move.
/// Reopens the sticky notes saved for the current task file. False when the file can't be read
/// yet, so nothing was restored or forgotten and it's worth trying again.
fn restore_stickies(app: &AppHandle) -> bool {
    let Ok(list) = store::load() else { return false };
    let titles: std::collections::HashMap<String, String> = list.tasks().map(|t| (t.id.to_string(), t.title.clone())).collect();
    stickies::restore(app, |id| titles.get(id).cloned(), !crate::startup::stickies_hidden())
}

fn watch(app: AppHandle, identity_just_registered: bool, mut restored: bool) {
    std::thread::spawn(move || {
        if identity_just_registered {
            std::thread::sleep(Duration::from_secs(4)); // let Windows index the new shortcut
        }
        let mut last = None;
        let mut ticks = 0u32;
        loop {
            ticks += 1;
            if ticks % 7 == 0 {
                launch::heartbeat(); // ~every 5s; lets agents know we're running
            }
            let path = store::path().ok();
            let stamp = path.as_ref().and_then(|p| std::fs::metadata(p).ok()).map(|m| (m.modified().ok(), m.len()));
            let now = Some((path, stamp, store::today()));
            if now != last {
                last = now;
                // Give tasks typed straight into the file their ids and dates (writes only if needed).
                let _ = store::change(desk::rollover);
                if let Ok(list) = store::load() {
                    notify::new_tasks(&app, &unseen(&list));
                    update_badge(&app, &list);
                    if !restored { restored = restore_stickies(&app); }
                }
                let _ = app.emit("tasks-changed", ());
            }
            std::thread::sleep(Duration::from_millis(700));
        }
    });
}

/// Agents' tasks this computer hasn't announced yet. Remembered per computer (in
/// `~/.tinytasks/notified`), so with a synced file each machine notifies once.
fn unseen(list: &store::List) -> Vec<Task> {
    let state = store::data_dir().join("notified");
    let Ok(file) = store::path() else { return Vec::new() };
    let file = file.to_string_lossy().into_owned();
    let key = |t: &Task| format!("{}:{}", t.id, t.created_at);
    let saved = std::fs::read_to_string(&state).unwrap_or_default();
    let mut lines = saved.lines();
    let from_agents: Vec<&Task> = list.tasks().filter(|t| !t.agent.is_empty()).collect();
    let seen: HashSet<String> = if lines.next() == Some(file.as_str()) {
        lines.map(String::from).collect()
    } else {
        // A new file: don't announce its whole history, only what just arrived.
        let recent = store::now() - 120;
        from_agents.iter().filter(|t| t.created_at < recent).map(|t| key(t)).collect()
    };
    let new: Vec<Task> =
        from_agents.iter().filter(|t| t.done_at.is_none() && !seen.contains(&key(t))).map(|t| (*t).clone()).collect();
    let all: Vec<String> = from_agents.iter().map(|t| key(t)).collect();
    let out = std::iter::once(file).chain(all).collect::<Vec<_>>().join("\n");
    if out != saved {
        let _ = std::fs::write(&state, out);
    }
    new
}

// ---- commands the window calls ----

/// Reloads after a change so the window, badge and file agree.
fn reply(app: &AppHandle) -> Res<Vec<Task>> {
    let list = store::load()?;
    update_badge(app, &list);
    let _ = app.emit("tasks-changed", ());
    Ok(store::for_ui(&list))
}

// Reads for the window are async commands, so they run off the main thread and a large file
// never stalls the window while it's read.
#[tauri::command]
async fn list() -> Res<Vec<Task>> {
    Ok(store::for_ui(&store::load()?))
}

#[tauri::command]
async fn get_desk() -> Res<desk::Snapshot> {
    desk::snapshot(&store::load()?)
}

fn desk_reply(app: &AppHandle) -> Res<desk::Snapshot> {
    let list = store::load()?;
    update_badge(app, &list);
    let _ = app.emit("tasks-changed", ());
    desk::snapshot(&list)
}

#[tauri::command]
fn review_desk(app: AppHandle, date: String, proposal_id: String, accept: bool) -> Res<desk::Snapshot> {
    store::change(|list| desk::review(list, &date, &proposal_id, accept))?;
    desk_reply(&app)
}

#[tauri::command]
fn edit_desk_time(app: AppHandle, date: String, item: desk::Item, proposal_id: Option<String>, expected_item: Option<desk::Item>) -> Res<desk::Snapshot> {
    let state = store::change(|list| {
        if let Some(expected)=&expected_item {
            let snapshot=desk::snapshot(list)?;
            let items=if let Some(id)=proposal_id.as_deref(){&snapshot.proposal.as_ref().filter(|p|p.id==id).ok_or("Suggestion changed")?.items}else{&snapshot.items};
            if items.iter().find(|i|i.id==item.id)!=Some(expected){return Err("Desk time changed during dragging. Try again.".into());}
        }
        desk::edit_time(list, &date, item, proposal_id.as_deref())?;
        desk::snapshot(list)
    })?;
    let _ = app.emit("tasks-changed", ());
    Ok(state)
}

#[tauri::command]
fn desk_haptic(app: AppHandle) -> Res<()> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSHapticFeedbackManager, NSHapticFeedbackPattern, NSHapticFeedbackPerformanceTime, NSHapticFeedbackPerformer};
        app.run_on_main_thread(|| {
            NSHapticFeedbackManager::defaultPerformer().performFeedbackPattern_performanceTime(
                NSHapticFeedbackPattern::Alignment, NSHapticFeedbackPerformanceTime::Default,
            );
        }).map_err(|error| error.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = app; Ok(()) }
}

#[tauri::command]
fn add_to_desk(app: AppHandle, date: String, id: i64, proposal_id: Option<String>) -> Res<desk::Snapshot> {
    store::change(|list| desk::add_item(list, &date, id, proposal_id.as_deref()))?;
    desk_reply(&app)
}

#[tauri::command]
fn set_work_hours(app: AppHandle, start: String, end: String) -> Res<desk::Snapshot> {
    store::change(|list| desk::set_hours(list, &start, &end))?;
    desk_reply(&app)
}

/// A note remains readable after completion, including beyond the list's retention window.
#[tauri::command]
async fn list_note(id: i64) -> Res<Vec<Task>> {
    Ok(store::load()?.note_tasks(id))
}

#[tauri::command]
fn add_subtask(app: AppHandle, parent_id: i64, title: String) -> Res<Vec<Task>> {
    let title = title.trim();
    if title.is_empty() { return Err("A subtask needs a title.".into()); }
    store::change(|l| l.add_subtask(parent_id, store::NewTask {
        title, details: "", agent: "", chat: "", link: "", priority: None, due: None, mydesk: false,
    }))?;
    reply(&app)
}

#[tauri::command]
fn set_subtask_mode(app: AppHandle, id: i64, ordered: bool) -> Res<Vec<Task>> {
    store::change(|l| l.set_subtask_mode(id, ordered))?;
    reply(&app)
}

#[tauri::command]
fn reorder_tasks(app: AppHandle, ids: Vec<i64>, expected_ids: Vec<i64>) -> Res<Vec<Task>> {
    store::change(|l| l.reorder_tasks(&ids, &expected_ids))?;
    reply(&app)
}

#[tauri::command]
fn reorder_subtasks(app: AppHandle, parent_id: i64, ids: Vec<i64>, expected_ids: Option<Vec<i64>>) -> Res<Vec<Task>> {
    store::change(|l| {
        if expected_ids.as_ref().is_some_and(|ids| *ids != l.children(parent_id).iter().map(|t|t.id).collect::<Vec<_>>()) {return Err("Subtasks changed. Try again.".into());}
        l.reorder_subtasks(parent_id, &ids)
    })?;
    reply(&app)
}

/// User entry keeps the selected list and view's default due date, with no agent notification.
#[tauri::command]
fn add_task(app: AppHandle, title: String, mydesk: bool, chat: Option<String>, due: Option<String>) -> Res<Vec<Task>> {
    let title = title.trim();
    if due.as_deref().is_some_and(|d| !store::valid_due(d)) { return Err("due must be YYYY-MM-DD".into()); }
    if !title.is_empty() {
        store::change(|l| {
            let t = store::NewTask { title, details: "", agent: "", chat: chat.as_deref().unwrap_or(""), link: "", priority: None, due: due.as_deref(), mydesk };
            let id = l.add(t);
            if mydesk { desk::include_created_task(l, id)?; }
            Ok(id)
        })?;
    }
    reply(&app)
}

/// The error for an edit whose starting text changed meanwhile (the window looks for it).
const EDIT_CONFLICT: &str = "Changed somewhere else while you were editing.";
const TASK_SWAPPED: &str = "This task was replaced in the list file while you were editing (the file changed on another computer or in another app). Your text is still here.";

/// Puts two versions of a task's title or details together line by line (see merge.rs): the
/// text, or null when they changed the same lines. Used for text that arrives while typing.
#[tauri::command]
fn merge_text(base: String, mine: String, theirs: String) -> Option<String> {
    crate::merge::merge3(&base, &mine, &theirs)
}

/// The user rewording a task or its details (any task, agents' included).
///
/// `expected` is the title or details as they were when editing began. If that text changed
/// somewhere else meanwhile (an agent, another window, another computer), nothing is saved and
/// the edit gets a conflict to settle, rather than silently replacing the newer text.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn edit_task(app: AppHandle, id: i64, title: Option<String>, details: Option<String>, chat: Option<String>, expected_source: Option<serde_json::Value>, expected: Option<String>, expected_uid: Option<String>) -> Res<Vec<Task>> {
    let title = title.as_deref().map(str::trim);
    if title.is_some_and(str::is_empty) {
        return Err("A task needs a title.".into());
    }
    store::change(|l| {
        let Some(current) = l.get(id) else { return Err("That task is gone.".into()) };
        // The list file was replaced and this number is now another task: never write into it.
        let same_task = match (&expected_uid, &current.uid) {
            (Some(want), Some(have)) => want == have,
            (Some(_), None) => false,
            (None, _) => true,
        };
        if !same_task { return Err(TASK_SWAPPED.into()); }
        let (mut title, mut details) = (title.map(str::to_string), details.clone());
        if let Some(expected) = &expected {
            // Changed somewhere else since the edit began: put both together line by line when
            // the task is surely the same one and they touch different lines; otherwise ask.
            let now = if title.is_some() { &current.title } else { &current.details };
            if now != expected {
                let mine = title.as_deref().or(details.as_deref()).unwrap_or_default();
                let merged = (expected_uid.is_some() && current.uid.is_some())
                    .then(|| crate::merge::merge3(expected, mine, now)).flatten();
                match merged {
                    Some(m) if title.is_some() => title = Some(m),
                    Some(m) => details = Some(m),
                    None => return Err(EDIT_CONFLICT.into()),
                }
            }
        }
        let changes = store::Changes { title: title.as_deref(), details: details.as_deref(), chat: chat.as_deref(), ..Default::default() };
        if let Some(expected) = &expected_source {
            let task=l.get(id).unwrap();
            if expected["chat"]!=task.chat || expected["parent_id"]!=serde_json::json!(task.parent_id) || expected["done_at"]!=serde_json::json!(task.done_at) {return Err("Task changed during dragging. Try again.".into());}
            if let Some(destination)=chat.as_deref(){crate::agent_state::resolve_list(l,destination)?;}
        }
        if let Some(destination) = chat.as_deref() {
            let source = l.get(id).unwrap().chat.clone();
            l.preserve_chat(&source);
            l.preserve_chat(destination);
        }
        Ok(l.update(id, changes))
    })?;
    reply(&app)
}

#[tauri::command]
fn list_chats() -> Res<Vec<String>> {
    Ok(store::load()?.chats())
}

#[tauri::command]
fn create_list(app: AppHandle, name: String) -> Res<Vec<String>> {
    store::change(|l| l.create_chat(&name))?;
    let _ = app.emit("tasks-changed", ());
    list_chats()
}

#[tauri::command]
fn rename_list(app: AppHandle, name: String, new_name: String) -> Res<Vec<Task>> {
    store::rename_chat(&name, &new_name)?;
    reply(&app)
}

/// Changes that lose or move tasks, or answer an agent as the user, come only from the windows
/// that show tasks: the main window and sticky notes. Settings, Basics and the first-start
/// window never need them, so they can't make them.
fn task_window(window: &tauri::WebviewWindow) -> Res<()> {
    let l = window.label();
    if l == "main" || l.starts_with("note-") { Ok(()) } else { Err("Only a task window can do this.".into()) }
}

#[tauri::command]
fn archive_list(app: AppHandle, window: tauri::WebviewWindow, name: String) -> Res<String> {
    task_window(&window)?;
    let path = store::archive_chat(&name)?;
    reply(&app)?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
fn delete_list(app: AppHandle, window: tauri::WebviewWindow, name: String) -> Res<Vec<Task>> {
    task_window(&window)?;
    store::delete_chat(&name)?;
    reply(&app)
}

#[tauri::command]
fn ensure_sidebar_visible(app: AppHandle) -> Res<()> {
    let window = app.get_webview_window("main").ok_or("The task window isn't available.")?;
    let scale = window.scale_factor().map_err(|e| e.to_string())?;
    let inner = window.inner_size().map_err(|e| e.to_string())?;
    let size = inner.to_logical::<f64>(scale);
    if size.width < 720.0 {
        let mut width: f64 = 860.0;
        if let Some(monitor) = window.current_monitor().map_err(|e| e.to_string())? {
            let area = monitor.work_area();
            let outer = window.outer_size().map_err(|e| e.to_string())?;
            let decoration = outer.width.saturating_sub(inner.width) as f64;
            width = width.min((area.size.width as f64 - decoration) / scale).max(720.0);
            let mut position = window.outer_position().map_err(|e| e.to_string())?;
            let rightmost = area.position.x + area.size.width as i32 - (width * scale + decoration).ceil() as i32;
            position.x = position.x.min(rightmost).max(area.position.x);
            window.set_position(position).map_err(|e| e.to_string())?;
        }
        window.set_size(tauri::LogicalSize::new(width, size.height)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
fn set_done(app: AppHandle, id: i64, done: bool) -> Res<Vec<Task>> {
    store::change(|l| Ok(l.set_done(id, done)))?;
    reply(&app)
}

#[tauri::command]
fn set_priority(app: AppHandle, id: i64, priority: Option<i64>) -> Res<Vec<Task>> {
    if priority.is_some_and(|p| !store::valid_priority(p)) {
        return Err("priority must be 0-3".into());
    }
    store::change(|l| Ok(l.update(id, store::Changes { priority: Some(priority), ..Default::default() })))?;
    reply(&app)
}

#[tauri::command]
fn set_color(app: AppHandle, id: i64, color: Option<String>) -> Res<Vec<Task>> {
    if color.as_deref().is_some_and(|c| !store::valid_color(c)) {
        return Err(format!("color must be one of {}", store::COLORS.join(", ")));
    }
    store::change(|l| Ok(l.update(id, store::Changes { color: Some(color.as_deref()), ..Default::default() })))?;
    reply(&app)
}

#[tauri::command]
fn set_due(app: AppHandle, id: i64, due: Option<String>) -> Res<Vec<Task>> {
    if due.as_deref().is_some_and(|d| !store::valid_due(d)) {
        return Err("due must be YYYY-MM-DD".into());
    }
    store::change(|l| Ok(l.update(id, store::Changes { due: Some(due.as_deref()), ..Default::default() })))?;
    reply(&app)
}

#[tauri::command]
fn set_desk(app: AppHandle, id: i64, on: bool) -> Res<Vec<Task>> {
    store::change(|l| Ok(l.update(id, store::Changes { mydesk: Some(on), ..Default::default() })))?;
    reply(&app)
}

#[tauri::command]
fn delete_task(app: AppHandle, window: tauri::WebviewWindow, id: i64) -> Res<Vec<Task>> {
    task_window(&window)?;
    store::change(|l| Ok(l.delete(id)))?;
    // A stack lets a deleted task go; the nearest task behind comes forward if it was in front.
    crate::stacks::let_go(&app, &id.to_string());
    reply(&app)
}

/// Links come from agents, which may have read untrusted content, so only web links and
/// deep links into chat/editor apps are opened, never arbitrary protocol handlers or files.
pub(crate) const LINK_SCHEMES: &[&str] = &[
    "https", "http", "mailto", "claude", "cursor", "vscode", "vscode-insiders", "windsurf",
    "zed", "slack", "linear", "notion", "figma", "obsidian", "msteams", "discord",
];

#[tauri::command]
fn open_link(id: i64) -> Res<()> {
    let task = store::load()?.get(id).ok_or("That task is gone.")?;
    let link = task.link.trim();
    let scheme = link.split_once(':').map(|(s, _)| s.to_ascii_lowercase()).unwrap_or_default();
    if !LINK_SCHEMES.contains(&scheme.as_str()) {
        return Err(format!("Won't open {scheme}: links"));
    }
    open::that_detached(link).map_err(|e| e.to_string())
}

/// The main window asks now and then whether to show its "Star on GitHub" card.
#[tauri::command]
fn star_card_due(window: tauri::WebviewWindow) -> Res<bool> {
    if window.label() != "main" { return Ok(false); }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?;
    crate::starcard::due(&crate::store::data_dir().join("star-card.json"), now.as_secs() as i64)
}

#[tauri::command]
fn star_card_close() -> Res<()> {
    crate::starcard::close(&crate::store::data_dir().join("star-card.json"))
}

#[tauri::command]
fn open_about_link(destination: &str) -> Res<()> {
    let url = match destination {
        "source" => "https://github.com/SandpiperMediaGroup/tinytasks",
        "releases" => crate::updates::RELEASES_URL,
        "agent-setup" => "https://github.com/SandpiperMediaGroup/tinytasks/blob/main/docs/agent-setup.md",
        "feedback" => "https://github.com/SandpiperMediaGroup/tinytasks/issues/new",
        _ => return Err("Unknown About link.".into()),
    };
    open::that_detached(url).map_err(|e| e.to_string())
}

#[tauri::command]
fn app_info(app: AppHandle) -> Res<serde_json::Value> {
    let executable = std::env::current_exe().map_err(|_| "Could not locate the TinyTasks executable.".to_string())?;
    Ok(serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "updates": crate::selfupdate::info(&app),
        "mcp": { "mcpServers": { "tinytasks": { "command": executable, "args": ["mcp"] } } }
    }))
}

#[tauri::command]
async fn check_for_updates(app: AppHandle, force: bool) -> Res<crate::updates::Status> {
    let status = tauri::async_runtime::spawn_blocking(move || crate::updates::check(force))
        .await.map_err(|_| "The update check could not finish.".to_string())??;
    let _ = app.emit("updates-changed", &status);
    Ok(status)
}

#[derive(serde::Serialize)]
struct Location {
    /// The folder, in full.
    folder: String,
    /// The last couple of folder names, or "This computer" for the default.
    short: String,
}

#[tauri::command]
fn location() -> Res<Location> {
    let (file, chosen) = store::location()?;
    let folder = file.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let short = if chosen {
        let names: Vec<String> = folder
            .components()
            .rev()
            .take(2)
            .map(|c| c.as_os_str().to_string_lossy().trim_end_matches(['\\', '/']).to_string())
            .collect();
        names.into_iter().rev().collect::<Vec<_>>().join(" › ")
    } else {
        "This computer".to_string()
    };
    Ok(Location { folder: folder.display().to_string(), short })
}

/// Asks for a folder and keeps the list there. `None` if the user cancelled.
#[tauri::command]
async fn pick_folder(app: AppHandle, window: tauri::WebviewWindow) -> Res<Option<String>> {
    task_window(&window)?;
    let start = store::path().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_default();
    let picked = app.dialog().file().set_title("Where should TinyTasks keep your list?").set_directory(start.clone()).blocking_pick_folder();
    let Some(dir) = picked.and_then(|p| p.into_path().ok()) else { return Ok(None) };
    // Anything typed belongs to the list it was typed in: save it before switching, or stay.
    let open: Vec<String> = app.webview_windows().into_keys().filter(|l| l == "main" || stickies::is_sticky(l)).collect();
    let failed = flush_windows(&app, &open);
    if !failed.is_empty() { return Err("An edit couldn't be saved, so TinyTasks kept using this list. Save or cancel the edit, then try again.".into()); }
    let msg = store::use_folder(&dir)?;
    if store::path()?.parent() != Some(start.as_path()) {
        // Task IDs belong to a file. Don't let a note accidentally edit the same ID in another list.
        for (label, window) in app.webview_windows() {
            if label.starts_with("note-") { let _ = window.close(); }
        }
    }
    let _ = app.emit("tasks-changed", ());
    Ok(Some(msg))
}

/// An archive that couldn't finish, if any: the window offers to try again or set it aside.
#[tauri::command]
fn archive_problem() -> Option<String> {
    store::archive_problem()
}

#[tauri::command]
fn set_aside_archive(app: AppHandle, window: tauri::WebviewWindow) -> Res<String> {
    if window.label() != "main" { return Err("Only the main window can do this.".into()); }
    let msg = store::set_aside_archive()?;
    let _ = app.emit("tasks-changed", ());
    Ok(msg)
}

/// Opens tasks.md in the user's markdown editor.
#[tauri::command]
fn open_file() -> Res<()> {
    let p = store::path()?;
    if !p.exists() {
        return Err("There's no file yet. It's created with your first task.".into());
    }
    open::that_detached(p).map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_settings(app: AppHandle, section: Option<String>) -> Res<()> {
    // The menus open Settings at a section (about, updates, agents, shortcuts).
    let section = section.filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    if let Some(window) = app.get_webview_window("settings") {
        if let Some(section) = &section { let _ = window.emit("settings-section", section.clone()); }
        window.unminimize().map_err(|e| e.to_string())?;
        window.show().map_err(|e| e.to_string())?;
        return window.set_focus().map_err(|e| e.to_string());
    }
    let page = match &section { Some(s) => format!("settings.html#{s}"), None => "settings.html".into() };
    let builder = tauri::WebviewWindowBuilder::new(&app, "settings", tauri::WebviewUrl::App(page.into()))
        .title("Settings — TinyTasks")
        .inner_size(760.0, 640.0)
        .min_inner_size(380.0, 420.0)
        .center()
        .disable_drag_drop_handler();
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(16.0, 25.0));
    // Windows and Linux: the page draws a slim title bar with its own close button.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.decorations(false);
    builder.build().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn close_settings(window: tauri::WebviewWindow) -> Res<()> {
    if window.label() != "settings" { return Err("Only Settings can be closed here.".into()); }
    window.close().map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_note(app: AppHandle, id: i64) -> Res<()> {
    let task = store::load()?.get(id).ok_or("That task is gone.")?;
    stickies::open(&app, &id.to_string(), &task.title, stickies::Place::Default)
}

/// The + on a sticky note: a new task in the same list, as a sticky note beside this one, ready
/// for its title.
#[tauri::command]
async fn new_sticky(app: AppHandle, window: tauri::WebviewWindow, chat: Option<String>) -> Res<()> {
    if !stickies::is_sticky(window.label()) { return Err("Only sticky notes can do this.".into()); }
    let title = "New task";
    let id = store::change(|l| Ok(l.add(store::NewTask { title, details: "", agent: "", chat: chat.as_deref().unwrap_or(""), link: "", priority: None, due: None, mydesk: false })))?;
    reply(&app)?;
    stickies::open(&app, &id.to_string(), title, stickies::Place::Beside(window))
}

#[tauri::command]
fn close_note(app: AppHandle, window: tauri::WebviewWindow) -> Res<()> {
    if !stickies::is_sticky(window.label()) { return Err("Only sticky notes can be closed here.".into()); }
    // In a stack, X closes only the front task; the nearest one behind comes forward.
    if let Some(front) = stickies::path_of(&window) {
        if !stickies::behind(window.label()).is_empty() && crate::stacks::let_go(&app, &front) { return Ok(()); }
    }
    window.close().map_err(|e| e.to_string())
}

#[tauri::command]
fn get_empty_list_cleanup()->Res<serde_json::Value>{store::empty_list_cleanup()}
#[tauri::command]
fn archive_empty_lists(app:AppHandle,window:tauri::WebviewWindow)->Res<serde_json::Value>{task_window(&window)?;let result=store::archive_empty_lists()?;reply(&app)?;Ok(result)}
#[tauri::command]
async fn get_task_questions(store_uuid:Option<String>,task_refs:Vec<serde_json::Value>)->Res<serde_json::Value>{
    let list=store::load()?;let state=crate::agent_state::load(&list)?;
    if let Some(id)=store_uuid {if state["store_uuid"]!=id{return Err(crate::agent_state::error("store_changed","Store changed"));}}
    // Every task's questions from one read of the file, however many tasks there are.
    let mut out=crate::questions::for_tasks(&list,&[])?;
    let mut all=Vec::new();
    for chunk in task_refs.chunks(200){
        let r=crate::questions::for_tasks(&list,chunk)?;
        all.extend(r["questions"].as_array().cloned().unwrap_or_default());
    }
    out["questions"]=serde_json::json!(all);
    Ok(out)
}
#[tauri::command]
fn submit_question_response(app:AppHandle,window:tauri::WebviewWindow,store_uuid:String,question_id:String,expected_revision_id:String,submission_id:String,outcome:String,answer:Option<serde_json::Value>)->Res<serde_json::Value>{
    task_window(&window)?;
    let args=serde_json::json!({"store_uuid":store_uuid,"question_id":question_id,"expected_revision_id":expected_revision_id,"submission_id":submission_id,"outcome":outcome,"answer":answer});
    let response=store::change(|l|crate::questions::submit(l,&args))?;let _=app.emit("tasks-changed",());Ok(response)
}

#[tauri::command]
fn open_detail_link(url:String)->Res<()>{
    let scheme=url.split_once(':').map(|(s,_)|s.to_ascii_lowercase()).unwrap_or_default();
    if !LINK_SCHEMES.contains(&scheme.as_str()) || url.chars().any(char::is_control) {return Err("Unsupported link".into());}
    open::that_detached(&url).map_err(|e|e.to_string())
}

/// Whether this computer should see the first-start window. `~/.tinytasks/welcomed` marks that
/// it has been shown (or skipped). Someone who already has a task list when this version first
/// starts is marked done, so updating never brings up the walkthrough.
fn first_start() -> bool {
    let marker = store::data_dir().join("welcomed");
    if marker.exists() { return false; }
    let Ok((file, chosen)) = store::location() else { return false };
    if chosen || file.exists() {
        let _ = std::fs::write(&marker, "");
        return false;
    }
    true
}

/// The first-start window: a short welcome, pick a look, and AI access. Opening it counts as
/// seeing it; closing it early skips the rest.
fn welcome_window(app: &AppHandle) -> Res<()> {
    let _ = std::fs::write(store::data_dir().join("welcomed"), "");
    if let Some(window) = app.get_webview_window("welcome") {
        window.unminimize().map_err(|e| e.to_string())?;
        window.show().map_err(|e| e.to_string())?;
        return window.set_focus().map_err(|e| e.to_string());
    }
    let builder = tauri::WebviewWindowBuilder::new(app, "welcome", tauri::WebviewUrl::App("welcome.html".into()))
        .title("Welcome to TinyTasks")
        .inner_size(600.0, 700.0)
        .min_inner_size(400.0, 460.0)
        .center()
        .disable_drag_drop_handler();
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(16.0, 25.0));
    // Windows and Linux: the page draws a slim title bar with its own close button.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.decorations(false);
    builder.build().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
async fn open_welcome(app: AppHandle) -> Res<()> { welcome_window(&app) }

#[tauri::command]
fn close_welcome(window: tauri::WebviewWindow) -> Res<()> {
    if window.label() != "welcome" { return Err("Only the welcome window can be closed here.".into()); }
    window.close().map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_basics(app: AppHandle) -> Res<()> {
    if let Some(window) = app.get_webview_window("basics") {
        window.unminimize().map_err(|e| e.to_string())?;
        window.show().map_err(|e| e.to_string())?;
        return window.set_focus().map_err(|e| e.to_string());
    }
    let builder = tauri::WebviewWindowBuilder::new(&app, "basics", tauri::WebviewUrl::App("basics.html".into()))
        .title("TinyTasks basics").inner_size(440.0, 600.0).min_inner_size(320.0, 300.0)
        .center().disable_drag_drop_handler();
    // Windows and Linux: the page draws a slim title bar with its own close button.
    #[cfg(not(target_os = "macos"))]
    let builder = builder.decorations(false);
    builder.build().map_err(|e|e.to_string())?;
    Ok(())
}
#[tauri::command]
fn close_basics(window: tauri::WebviewWindow) -> Res<()> {
    if window.label() != "basics" { return Err("Only Basics can be closed here.".into()); }
    window.close().map_err(|e|e.to_string())
}
