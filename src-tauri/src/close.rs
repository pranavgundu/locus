//! Closing the main window or quitting waits for the page to save its graph to version history,
//! but never for longer than `TIMEOUT`.

use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, Runtime, Window, WindowEvent};

/// How long the page has to save before the window closes anyway.
const TIMEOUT: Duration = Duration::from_secs(3);
const MAIN: &str = "main";

/// `Some(quit)` while the page is saving.
#[derive(Default)]
pub struct Closing(Mutex<Option<bool>>);

impl Closing {
    /// True if this starts a save. A quit asked for during a window close upgrades it.
    fn begin(&self, quit: bool) -> bool {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let first = state.is_none();
        *state = Some(quit || state.unwrap_or(false));
        first
    }

    fn take(&self) -> Option<bool> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

fn begin_close<R: Runtime>(app: &AppHandle<R>, quit: bool) {
    if !app.state::<Closing>().begin(quit) {
        return;
    }
    let _ = app.emit_to(MAIN, "locus://closing", ());
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(TIMEOUT);
        finish(&app);
    });
}

/// Close or quit as asked, once: whichever of the page and the timer comes first.
fn finish<R: Runtime>(app: &AppHandle<R>) {
    match app.state::<Closing>().take() {
        Some(true) => app.exit(0),
        Some(false) => {
            if let Some(window) = app.get_webview_window(MAIN) {
                let _ = window.destroy();
            }
        }
        None => {}
    }
}

#[tauri::command]
pub fn finish_close<R: Runtime>(app: AppHandle<R>) {
    finish(&app);
}

pub fn on_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event
        && window.label() == MAIN
    {
        api.prevent_close();
        begin_close(window.app_handle(), false);
    }
}

/// The default menu with its Quit item, which ends the process at once, replaced by one we see.
#[cfg(target_os = "macos")]
pub fn menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::menu::{Menu, MenuItem, MenuItemKind};
    let menu = Menu::default(app)?;
    if let Some(MenuItemKind::Submenu(first)) = menu.items()?.into_iter().next() {
        // Quit is the last item of the application menu.
        if let Some(last) = first.items()?.len().checked_sub(1) {
            first.remove_at(last)?;
        }
        let title = format!("Quit {}", app.package_info().name);
        first.append(&MenuItem::with_id(app, "quit", title, true, Some("Cmd+Q"))?)?;
    }
    Ok(menu)
}

#[cfg(target_os = "macos")]
pub fn on_menu_event<R: Runtime>(app: &AppHandle<R>, event: tauri::menu::MenuEvent) {
    if event.id() == "quit" {
        if app.get_webview_window(MAIN).is_some() {
            begin_close(app, true);
        } else {
            app.exit(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_save_per_close_and_quit_wins() {
        let closing = Closing::default();
        assert!(closing.begin(false));
        assert!(!closing.begin(true));
        assert!(!closing.begin(false));
        assert_eq!(closing.take(), Some(true));
        assert_eq!(closing.take(), None);
    }
}
