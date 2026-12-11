//! The app's menu bar (macOS) or window menu (Windows, Linux, opened from the header's app icon).
//! It replaces the old header dropdown: views, the sidebar, the task location, Settings and
//! help all live here. Custom items are forwarded to the main window as a `menu` event
//! carrying the item id, and the window's All commands list runs the same ids.
//!
//! Custom items carry no keyboard shortcuts: this round adds none, and shows none.

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Emitter, Manager, Wry};

/// Items whose text or check mark follows the main window's state.
pub struct MenuState {
    pub folder: MenuItem<Wry>,
    pub sidebar: CheckMenuItem<Wry>,
    pub views: Vec<(String, CheckMenuItem<Wry>)>,
}

fn item(app: &AppHandle, id: &str, text: &str) -> tauri::Result<MenuItem<Wry>> {
    MenuItem::with_id(app, id, text, true, None::<&str>)
}
fn check(app: &AppHandle, id: &str, text: &str) -> tauri::Result<CheckMenuItem<Wry>> {
    CheckMenuItem::with_id(app, id, text, true, false, None::<&str>)
}

pub fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let sep = || PredefinedMenuItem::separator(app);
    let mac = cfg!(target_os = "macos");
    let menu = Menu::new(app)?;

    if mac {
        // ⌘, already opened Settings from the window, so the menu shows the same key.
        let settings = MenuItem::with_id(app, "settings", "Settings…", true, Some("CmdOrCtrl+,"))?;
        menu.append(&Submenu::with_items(app, "TinyTasks", true, &[
            &item(app, "about", "About TinyTasks")?, &settings, &item(app, "updates", "Check for Updates…")?, &sep()?,
            &PredefinedMenuItem::services(app, None)?, &sep()?,
            &PredefinedMenuItem::hide(app, None)?, &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?, &sep()?,
            &PredefinedMenuItem::quit(app, None)?,
        ])?)?;
    }

    let folder = MenuItem::with_id(app, "folder-path", "This computer", false, None::<&str>)?;
    let file = Submenu::with_items(app, "File", true, &[
        &item(app, "new-task", "New Task")?,
        &item(app, "new-list", "New List…")?,
        &Submenu::with_items(app, "Sticky Notes", true, &[
            &item(app, "stickies-copy", "Copy All Sticky Notes")?,
            &item(app, "stickies-arrange", "Arrange Sticky Notes")?,
            &item(app, "stickies-toggle", "Hide or Show Sticky Notes")?,
        ])?,
        &sep()?,
        &MenuItem::with_id(app, "folder-label", "Task Location", false, None::<&str>)?,
        &folder,
        &item(app, "change-folder", "Change Folder…")?,
        &item(app, "open-file", "Open tasks.md")?,
    ])?;
    if mac {
        file.append(&sep()?)?;
        file.append(&PredefinedMenuItem::close_window(app, Some("Close Window"))?)?;
    } else {
        file.append(&sep()?)?;
        file.append(&item(app, "settings", "Settings…")?)?;
        file.append(&item(app, "quit", "Quit TinyTasks")?)?;
    }
    menu.append(&file)?;

    // Standard editing items; on macOS, copy and paste only work when these exist.
    menu.append(&Submenu::with_items(app, "Edit", true, &[
        &PredefinedMenuItem::undo(app, None)?, &PredefinedMenuItem::redo(app, None)?, &sep()?,
        &PredefinedMenuItem::cut(app, None)?, &PredefinedMenuItem::copy(app, None)?,
        &PredefinedMenuItem::paste(app, None)?, &PredefinedMenuItem::select_all(app, None)?, &sep()?,
        &item(app, "commands", "All Commands…")?,
    ])?)?;

    let views: Vec<(String, CheckMenuItem<Wry>)> =
        [("desk", "My Desk"), ("today", "Today"), ("upcoming", "Upcoming"), ("all", "All"), ("done", "Completed")]
            .iter()
            .map(|(id, text)| Ok((id.to_string(), check(app, &format!("view:{id}"), text)?)))
            .collect::<tauri::Result<_>>()?;
    let sidebar = check(app, "toggle-sidebar", "Show Sidebar")?;
    let view = Submenu::new(app, "View", true)?;
    for (_, v) in &views { view.append(v)?; }
    view.append(&sep()?)?;
    view.append(&sidebar)?;
    view.append(&sep()?)?;
    view.append(&item(app, "grouping", "Grouping and Ordering…")?)?;
    view.append(&item(app, "display", "Display Properties…")?)?;
    if mac {
        view.append(&sep()?)?;
        view.append(&PredefinedMenuItem::fullscreen(app, None)?)?;
    }
    menu.append(&view)?;

    if mac {
        menu.append(&Submenu::with_items(app, "Window", true, &[
            &PredefinedMenuItem::minimize(app, None)?, &PredefinedMenuItem::maximize(app, Some("Zoom"))?,
        ])?)?;
    }

    let help = Submenu::with_items(app, "Help", true, &[
        &item(app, "basics", "TinyTasks Basics")?,
        &item(app, "agents", "Connect Your Agents…")?,
        &sep()?,
        &item(app, "github", "TinyTasks on GitHub")?,
    ])?;
    if !mac {
        help.append(&item(app, "updates", "Check for Updates…")?)?;
        help.append(&item(app, "about", "About TinyTasks")?)?;
    }
    menu.append(&help)?;

    app.manage(MenuState { folder, sidebar, views });
    Ok(menu)
}

/// The whole menu, kept for the header's app icon on Windows and Linux.
pub struct AppMenu(pub Menu<Wry>);

/// Shows the menu: the menu bar on macOS. On Windows and Linux the main window draws its own
/// title bar, so the menu opens from a header button instead of a row under the title.
pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let menu = build(app)?;
    if cfg!(target_os = "macos") {
        app.set_menu(menu)?;
    } else {
        app.manage(AppMenu(menu));
    }
    app.on_menu_event(|app, e| {
        let id = e.id.as_ref().to_string();
        // The tray menu has its own handler for these; its Sticky Notes items come here too.
        if matches!(id.as_str(), "show" | "tray-quit") { return; }
        if id == "quit" { app.exit(0); return; }
        // Sticky note items work without bringing the main window forward.
        if id.starts_with("stickies-") { stickies_menu(app, &id); return; }
        crate::app::show(app);
        let _ = app.emit_to("main", "menu", id);
    });
    Ok(())
}

/// Sticky Notes items, from the menu or the tray.
pub fn stickies_menu(app: &AppHandle, id: &str) {
    match id {
        // Copying needs the main window's page (it builds the formatted text), not its window.
        "stickies-copy" => { let _ = app.emit_to("main", "menu", id); }
        "stickies-arrange" => { let _ = crate::arrange::arrange_stickies(app.clone()); }
        "stickies-toggle" => { let _ = crate::arrange::set_stickies_visible(app.clone(), !crate::arrange::any_visible(app)); }
        _ => {}
    }
}

/// Opens the menu under the header's app icon (Windows and Linux).
#[tauri::command]
pub fn show_app_menu(window: tauri::Window, x: f64, y: f64) {
    let app = window.app_handle().clone();
    if let Some(m) = app.try_state::<AppMenu>() {
        let _ = window.popup_menu_at(&m.0, tauri::LogicalPosition::new(x, y));
    }
}

#[tauri::command]
pub fn quit_app(app: AppHandle) { app.exit(0); }

/// Puts check marks where the main window's state says, and shows where the tasks live.
#[tauri::command]
pub fn sync_menu(app: AppHandle, view: String, sidebar: bool, folder: String) {
    let Some(m) = app.try_state::<MenuState>() else { return };
    let _ = m.sidebar.set_checked(sidebar);
    for (id, item) in &m.views { let _ = item.set_checked(*id == view); }
    if !folder.is_empty() { let _ = m.folder.set_text(folder); }
}
