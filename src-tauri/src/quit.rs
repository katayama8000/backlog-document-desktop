//! Quitting waits for the editor to save what was typed in the last moments (its saves are
//! debounced). macOS quits from the menu without asking the app, so the default Quit item is
//! replaced by one the app handles, and closing the window goes the same way: the webview is
//! asked to save, then calls `finish_quit`. A webview that does not answer cannot keep the app
//! open: it quits anyway after `SAVE_TIMEOUT`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::menu::{Menu, MenuEvent, MenuItem, MenuItemKind};
use tauri::{AppHandle, Emitter, Manager, Runtime, Window, WindowEvent};

/// Emitted to the webview; it saves unsaved edits, then calls `finish_quit`.
const QUIT_REQUESTED: &str = "quit-requested";
const QUIT_ID: &str = "app-quit";
const SAVE_TIMEOUT: Duration = Duration::from_secs(3);

static QUITTING: AtomicBool = AtomicBool::new(false);

/// The default menu, with the app menu's Quit replaced by [`QUIT_ID`] (same label and shortcut).
pub fn menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let menu = Menu::default(app)?;
    if cfg!(target_os = "macos")
        && let Some(MenuItemKind::Submenu(app_menu)) = menu.items()?.into_iter().next()
    {
        let items = app_menu.items()?;
        if let Some(MenuItemKind::Predefined(last)) = items.last()
            && last.text()?.starts_with("Quit")
        {
            let label = last.text()?;
            app_menu.remove_at(items.len() - 1)?;
            app_menu.append(&MenuItem::with_id(
                app,
                QUIT_ID,
                label,
                true,
                Some("CmdOrCtrl+Q"),
            )?)?;
        }
    }
    Ok(menu)
}

pub fn on_menu_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    if event.id() == QUIT_ID {
        request(app);
    }
}

pub fn on_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event {
        // The window is the app's only one: closing it quits, after saving.
        api.prevent_close();
        request(window.app_handle());
    }
}

/// Asks the webview to save, and quits after `SAVE_TIMEOUT` if it has not finished by then.
fn request<R: Runtime>(app: &AppHandle<R>) {
    if QUITTING.swap(true, Ordering::SeqCst) {
        return;
    }
    if app.emit(QUIT_REQUESTED, ()).is_err() {
        app.exit(0);
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(SAVE_TIMEOUT);
        app.exit(0);
    });
}

/// Called by the webview once its edits are saved.
#[tauri::command]
pub fn finish_quit<R: Runtime>(app: AppHandle<R>) {
    app.exit(0);
}
