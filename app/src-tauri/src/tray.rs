//! System tray / menu bar item: the app's only presence while the window is closed.

use hizir_core::domain::Language;
use tauri::{
    AppHandle, Wry,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use crate::{AppState, i18n, window};

/// Live handles to tray menu items so language changes update them without a restart.
pub struct TrayMenu {
    open: MenuItem<Wry>,
    pause_all: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

impl std::fmt::Debug for TrayMenu {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("TrayMenu").finish_non_exhaustive()
    }
}

impl TrayMenu {
    pub fn set_language(&self, language: Language) {
        let strings = i18n::strings(language);
        let _ = self.open.set_text(strings.open);
        let _ = self.pause_all.set_text(strings.pause_all);
        let _ = self.quit.set_text(strings.quit);
    }
}

pub fn create(app: &AppHandle, state: &AppState) -> tauri::Result<TrayMenu> {
    let strings = i18n::strings(state.sink.language());
    let open = MenuItem::with_id(app, "open", strings.open, true, None::<&str>)?;
    let pause_all = MenuItem::with_id(app, "pause_all", strings.pause_all, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", strings.quit, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &pause_all, &quit])?;
    let engine = state.engine.clone();
    let mut builder = TrayIconBuilder::with_id("main")
        .tooltip("Hızır")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "open" => window::show_main(app),
            "pause_all" => {
                let engine = engine.clone();
                tauri::async_runtime::spawn(async move {
                    for view in engine.snapshot() {
                        let _ = engine.pause(view.id).await;
                    }
                });
            }
            "quit" => {
                let engine = engine.clone();
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    engine.shutdown().await;
                    app.exit(0);
                });
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window::show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(TrayMenu {
        open,
        pause_all,
        quit,
    })
}
