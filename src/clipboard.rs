//! Rich copy: puts HTML and plain text on the system clipboard together, so a task pastes into
//! OneNote, Word, Outlook or mail with its formatting and into plain-text places as Markdown.
//! The same as TinyNotes' clipboard.rs, without the note images.

use std::sync::Mutex;

/// Kept open for the life of the app: on Linux, what we copied is only offered while the
/// clipboard object that copied it is alive.
static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

#[tauri::command]
pub fn copy_rich(html: String, text: String) -> Result<(), String> {
    let mut guard = CLIPBOARD.lock().map_err(|_| "The clipboard is busy. Try again.".to_string())?;
    if guard.is_none() { *guard = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?); }
    guard.as_mut().unwrap().set_html(html, Some(text)).map_err(|e| e.to_string())
}
