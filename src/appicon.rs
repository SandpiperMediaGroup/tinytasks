//! Paints the app icon in the current theme's sticky color while the app runs: the Dock
//! icon on macOS, the window and taskbar icons on Windows and Linux, and the tray icon.
//! The installed icon (Finder, Start menu, app lists) stays Parchment yellow. On macOS the
//! Dock gets icons/dock/, square art rounded like the installed macOS icon.
//! The images come from `python scripts/make_icons.py`.

use std::sync::Mutex;
use tauri::image::Image;
use tauri::{AppHandle, Manager};

/// One icon per theme, as drawn by scripts/make_icons.py.
const ICONS: [(&str, &[u8]); 12] = [
    ("parchment", include_bytes!("../icons/themes/parchment.png")),
    ("midnight", include_bytes!("../icons/themes/midnight.png")),
    ("forest", include_bytes!("../icons/themes/forest.png")),
    ("solarized", include_bytes!("../icons/themes/solarized.png")),
    ("paper", include_bytes!("../icons/themes/paper.png")),
    ("newsprint", include_bytes!("../icons/themes/newsprint.png")),
    ("harbor", include_bytes!("../icons/themes/harbor.png")),
    ("dusk", include_bytes!("../icons/themes/dusk.png")),
    ("graphite", include_bytes!("../icons/themes/graphite.png")),
    ("seaglass", include_bytes!("../icons/themes/seaglass.png")),
    ("tomato", include_bytes!("../icons/themes/tomato.png")),
    ("snowfall", include_bytes!("../icons/themes/snowfall.png")),
];

/// The same notes without the check, for the tray to draw its open count on.
const BLANK: [(&str, &[u8]); 12] = [
    ("parchment", include_bytes!("../icons/tray/parchment.png")),
    ("midnight", include_bytes!("../icons/tray/midnight.png")),
    ("forest", include_bytes!("../icons/tray/forest.png")),
    ("solarized", include_bytes!("../icons/tray/solarized.png")),
    ("paper", include_bytes!("../icons/tray/paper.png")),
    ("newsprint", include_bytes!("../icons/tray/newsprint.png")),
    ("harbor", include_bytes!("../icons/tray/harbor.png")),
    ("dusk", include_bytes!("../icons/tray/dusk.png")),
    ("graphite", include_bytes!("../icons/tray/graphite.png")),
    ("seaglass", include_bytes!("../icons/tray/seaglass.png")),
    ("tomato", include_bytes!("../icons/tray/tomato.png")),
    ("snowfall", include_bytes!("../icons/tray/snowfall.png")),
];

/// The glyph's color where it isn't the usual dark ink (dark or saturated stickies), so the
/// tray count stays readable. Keep in step with THEMES in scripts/make_icons.py.
const INK: [(&str, [u8; 3]); 5] = [
    ("newsprint", [255, 255, 255]),
    ("harbor", [255, 160, 112]),
    ("graphite", [106, 173, 255]),
    ("tomato", [255, 247, 234]),
    ("snowfall", [255, 255, 255]),
];

/// The Dock's icon per theme on macOS: the same art as the installed icon, rounded the way
/// macOS 26 rounds it, so the Dock looks the same whether the app is open or closed.
#[cfg(target_os = "macos")]
const DOCK: [(&str, &[u8]); 12] = [
    ("parchment", include_bytes!("../icons/dock/parchment.png")),
    ("midnight", include_bytes!("../icons/dock/midnight.png")),
    ("forest", include_bytes!("../icons/dock/forest.png")),
    ("solarized", include_bytes!("../icons/dock/solarized.png")),
    ("paper", include_bytes!("../icons/dock/paper.png")),
    ("newsprint", include_bytes!("../icons/dock/newsprint.png")),
    ("harbor", include_bytes!("../icons/dock/harbor.png")),
    ("dusk", include_bytes!("../icons/dock/dusk.png")),
    ("graphite", include_bytes!("../icons/dock/graphite.png")),
    ("seaglass", include_bytes!("../icons/dock/seaglass.png")),
    ("tomato", include_bytes!("../icons/dock/tomato.png")),
    ("snowfall", include_bytes!("../icons/dock/snowfall.png")),
];

#[cfg(target_os = "macos")]
fn dock_png(theme: &str) -> &'static [u8] {
    DOCK.iter().find(|(id, _)| *id == theme).map(|(_, b)| *b).unwrap_or(DOCK[0].1)
}

static CURRENT: Mutex<Option<String>> = Mutex::new(None);

/// The theme the icon was last painted for (Parchment until the UI says otherwise).
pub fn theme() -> String {
    CURRENT.lock().ok().and_then(|t| t.clone()).unwrap_or_else(|| "parchment".into())
}

/// The theme's icon as PNG bytes (Parchment for an unknown theme).
pub fn png(theme: &str) -> &'static [u8] {
    ICONS.iter().find(|(id, _)| *id == theme).map(|(_, b)| *b).unwrap_or(ICONS[0].1)
}

/// The theme's note without its check, as PNG bytes.
pub fn blank(theme: &str) -> &'static [u8] {
    BLANK.iter().find(|(id, _)| *id == theme).map(|(_, b)| *b).unwrap_or(BLANK[0].1)
}

/// The glyph color (the check, the tray's count) for a theme's note.
pub fn ink(theme: &str) -> [u8; 3] {
    INK.iter().find(|(id, _)| *id == theme).map(|(_, c)| *c).unwrap_or([40, 36, 30])
}

/// Every window calls this when it loads and when the theme changes. A new window just
/// takes the current icon; a theme change repaints everything.
#[tauri::command]
pub fn set_app_icon(app: AppHandle, window: tauri::WebviewWindow, theme: String) {
    if !ICONS.iter().any(|(id, _)| *id == theme) { return; }
    let changed = {
        let Ok(mut current) = CURRENT.lock() else { return };
        let changed = current.as_deref() != Some(theme.as_str());
        *current = Some(theme.clone());
        changed
    };
    let Ok(icon) = Image::from_bytes(png(&theme)) else { return };
    #[cfg(not(target_os = "macos"))]
    {
        if changed { for w in app.webview_windows().values() { let _ = w.set_icon(icon.clone()); } }
        else { let _ = window.set_icon(icon.clone()); }
    }
    #[cfg(target_os = "macos")]
    let _ = &window;
    if !changed { return; }
    #[cfg(target_os = "macos")]
    {
        let bytes = dock_png(&theme);
        let _ = app.run_on_main_thread(move || dock(bytes));
    }
    // The tray shows the same sticky with the open count, so redraw it.
    crate::app::refresh_badge(&app);
    let _ = icon;
}

/// Paints the Dock icon as soon as the app starts, before any window has said which theme
/// it uses.
pub fn init(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    { let _ = app.run_on_main_thread(|| dock(dock_png("parchment"))); }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

#[cfg(target_os = "macos")]
fn dock(png: &'static [u8]) {
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let data: *mut AnyObject = msg_send![class!(NSData), dataWithBytes: png.as_ptr().cast::<std::ffi::c_void>(), length: png.len()];
        let alloc: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        let image: Option<Retained<AnyObject>> = msg_send![alloc, initWithData: data];
        let _: () = msg_send![app, setApplicationIconImage: image.as_deref()];
    }
}
