//! System tray / menu bar item: the app's only presence while the window is closed.

use tauri::{
    AppHandle,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

use crate::{AppState, i18n, window};

pub fn create(app: &AppHandle, state: &AppState) -> tauri::Result<()> {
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
    Ok(())
}
