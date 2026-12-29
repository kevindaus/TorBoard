// Without this, Windows opens a console next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod engine;

use engine::{Engine, Status};
use std::{path::PathBuf, sync::Arc};
use tauri::{Manager, RunEvent, State};
use torboard_engine::{Connect, member::Summary};

#[tauri::command]
async fn status(engine: State<'_, Arc<Engine>>) -> Result<Status, ()> {
    Ok(engine.status().await)
}

#[tauri::command]
async fn communities(engine: State<'_, Arc<Engine>>) -> Result<Vec<Summary>, ()> {
    Ok(engine.communities())
}

/// The usual Mac menu, except that ⌘W is left to the window's own tabs.
#[cfg(target_os = "macos")]
fn menu(app: &tauri::AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{MenuBuilder, SubmenuBuilder};
    let about = SubmenuBuilder::new(app, "TorBoard")
        .about(None)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit").undo().redo().separator().cut().copy().paste().select_all().build()?;
    let window = SubmenuBuilder::new(app, "Window").minimize().maximize().fullscreen().build()?;
    MenuBuilder::new(app).items(&[&about, &edit, &window]).build()
}

fn main() {
    let filter = tracing_subscriber::EnvFilter::try_from_env("TORBOARD_LOG")
        .unwrap_or_else(|_| "error,torboard_engine=info,torboard_app=info".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).with_ansi(false).init();

    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.menu(menu);
    let app = builder
        .invoke_handler(tauri::generate_handler![status, communities])
        .setup(|app| {
            // The same variable as the command-line tool, so both can share a folder.
            let folder = match std::env::var_os("TORBOARD_HOME") {
                Some(folder) => PathBuf::from(folder),
                None => app.path().app_local_data_dir()?,
            };
            let engine = Arc::new(Engine::new(folder));
            app.manage(engine.clone());
            tauri::async_runtime::spawn(async move { engine.run(Connect::default()).await });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the app's own settings are valid");
    app.run(|app, event| {
        if let RunEvent::Exit = event {
            let engine = app.state::<Arc<Engine>>();
            tauri::async_runtime::block_on(engine.stop());
        }
    });
}
