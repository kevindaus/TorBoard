// Without this, Windows opens a console next to the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod draft;
mod engine;
mod keys;
mod map;
mod place;
mod updates;

use draft::Draft;
use engine::{Activity, Blocks, Closing, Engine, Problem, View, Ways};
use map::Map;
use place::{Choice, Place};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};
use tauri::{
    AppHandle, Manager, RunEvent, State, WindowEvent,
    menu::MenuBuilder,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
use torboard_core::work;
use torboard_core::{AccountId, RecordId};
use torboard_engine::{
    Connect, always_on,
    evidence::What,
    news::News,
    reading::{MainTopic, Person, Posts, Query, Whole},
    search::Found,
};

/// More than this at once become a single one.
const MOST_NOTIFICATIONS: usize = 3;

/// Given when the computer starts TorBoard, which then shows no window.
const IN_BACKGROUND: &str = "--background";

/// Solves and checks one posting puzzle, then exits. The puzzle runs code made
/// on the spot, which a system may only refuse in the finished, signed app.
const TRY_PUZZLE: &str = "--try-puzzle";

type App<'a> = State<'a, Arc<Engine>>;

/// Runs work that waits for the disk or the password store.
async fn wait<T: Send + 'static>(
    app: App<'_>,
    work: impl FnOnce(&Engine) -> Result<T, Problem> + Send + 'static,
) -> Result<T, Problem> {
    let engine = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || work(&engine))
        .await
        .map_err(|e| Problem::from(anyhow::Error::from(e)))?
}

#[tauri::command]
async fn view(app: App<'_>) -> Result<View, ()> {
    Ok(app.view().await)
}

#[tauri::command]
async fn create_account(app: App<'_>, nickname: String, in_file: bool) -> Result<(), Problem> {
    wait(app, move |e| e.create_account(&nickname, in_file)).await
}

#[tauri::command]
async fn restore_account(app: App<'_>, nickname: String, words: String, in_file: bool) -> Result<(), Problem> {
    wait(app, move |e| e.restore_account(&nickname, &words, in_file)).await
}

#[tauri::command]
async fn words(app: App<'_>) -> Result<String, Problem> {
    wait(app, |e| Ok(e.words()?)).await
}

#[tauri::command]
async fn confirm_backup(app: App<'_>) -> Result<(), Problem> {
    wait(app, |e| Ok(e.confirm_backup()?)).await
}

#[tauri::command]
async fn go_online(app: App<'_>) -> Result<(), Problem> {
    wait(app, |e| Ok(e.go_online()?)).await
}

#[tauri::command]
async fn create_community(app: App<'_>, name: String, description: String) -> Result<(), Problem> {
    Ok(app.found(&name, &description).await?)
}

#[tauri::command]
async fn cancel_community(app: App<'_>) -> Result<(), ()> {
    app.cancel_founding();
    Ok(())
}

#[tauri::command]
async fn join_community(app: App<'_>, link: String) -> Result<RecordId, Problem> {
    Ok(app.join(&link).await?)
}

#[tauri::command]
async fn invite(app: App<'_>, community: RecordId) -> Result<String, Problem> {
    Ok(app.invite(community).await?)
}

#[tauri::command]
async fn invite_myself(app: App<'_>) -> Result<String, Problem> {
    Ok(app.invite_myself().await?)
}

#[tauri::command]
async fn main_topics(app: App<'_>, community: RecordId) -> Result<Vec<MainTopic>, Problem> {
    wait(app, move |e| Ok(e.main_topics(community)?)).await
}

#[tauri::command]
async fn posts(app: App<'_>, community: RecordId, query: Query) -> Result<Posts, Problem> {
    wait(app, move |e| Ok(e.posts(community, &query)?)).await
}

#[tauri::command]
async fn whole(app: App<'_>, community: RecordId, post: RecordId) -> Result<Whole, Problem> {
    wait(app, move |e| Ok(e.whole(community, post)?)).await
}

#[tauri::command]
async fn person(app: App<'_>, account: AccountId, limit: usize) -> Result<Person, Problem> {
    wait(app, move |e| Ok(e.person(account, limit)?)).await
}

#[tauri::command]
async fn blocks(app: App<'_>) -> Result<Blocks, Problem> {
    wait(app, |e| Ok(e.blocks()?)).await
}

#[tauri::command]
async fn block(app: App<'_>, account: AccountId, blocked: bool) -> Result<(), Problem> {
    wait(app, move |e| Ok(e.block(account, blocked)?)).await
}

#[tauri::command]
async fn always_show(app: App<'_>, account: AccountId, always: bool) -> Result<(), Problem> {
    wait(app, move |e| Ok(e.always_show(account, always)?)).await
}

#[tauri::command]
async fn follow_list(app: App<'_>, community: RecordId, publisher: AccountId, follow: bool) -> Result<(), Problem> {
    wait(app, move |e| Ok(e.follow_list(community, publisher, follow)?)).await
}

#[tauri::command]
async fn follow_post(app: App<'_>, post: RecordId, follow: bool) -> Result<(), Problem> {
    wait(app, move |e| Ok(e.follow_post(post, follow)?)).await
}

#[tauri::command]
async fn follow_main_topic(app: App<'_>, community: RecordId, name: String, follow: bool) -> Result<(), Problem> {
    wait(app, move |e| Ok(e.follow_main_topic(community, &name, follow)?)).await
}

#[tauri::command]
async fn follows_post(app: App<'_>, community: RecordId, post: RecordId) -> Result<bool, Problem> {
    wait(app, move |e| Ok(e.follows_post(community, post)?)).await
}

#[tauri::command]
async fn follows_main_topic(app: App<'_>, community: RecordId, name: String) -> Result<bool, Problem> {
    Ok(app.follows_main_topic(community, &name))
}

#[tauri::command]
async fn mark_read(app: App<'_>, post: Option<RecordId>) -> Result<(), Problem> {
    wait(app, move |e| Ok(e.mark_read(post)?)).await
}

#[tauri::command]
async fn notify(app: App<'_>, on: bool) -> Result<(), Problem> {
    wait(app, move |e| Ok(e.notify(on)?)).await
}

/// Shows news as system notifications, unless the owner is looking at the app.
fn tell(app: &tauri::AppHandle, news: &[News]) {
    let looking = app.webview_windows().values().any(|w| w.is_focused().unwrap_or(false));
    if looking {
        return;
    }
    let show = |title: String, body: String| {
        if let Err(error) = app.notification().builder().title(title).body(body).show() {
            tracing::warn!(%error, "could not show a notification");
        }
    };
    if news.len() > MOST_NOTIFICATIONS {
        return show("TorBoard".into(), format!("{} posts have something new", news.len()));
    }
    for n in news {
        let who = &n.author.nickname;
        let what = match (n.replies, &n.main_topic) {
            (0, Some(topic)) => format!("{who} posted in {topic}"),
            (0, None) => format!("{who} posted"),
            (1, _) => format!("{who} replied"),
            (replies, _) => format!("{replies} new replies"),
        };
        show(what, n.title.clone());
    }
}

#[tauri::command]
async fn search(app: App<'_>, query: String, limit: usize) -> Result<Found, Problem> {
    wait(app, move |e| Ok(e.search(&query, limit)?)).await
}

#[tauri::command]
async fn introduce(app: App<'_>, text: String) -> Result<(), Problem> {
    Ok(app.introduce(&text)?)
}

#[tauri::command]
async fn explore(app: App<'_>, steps: u32) -> Result<Map, Problem> {
    Ok(app.explore(steps).await?)
}

#[tauri::command]
async fn link_communities(app: App<'_>, from: RecordId, to: RecordId) -> Result<(), Problem> {
    Ok(app.link(from, to)?)
}

#[tauri::command]
async fn write(app: App<'_>, community: RecordId, draft: Draft) -> Result<(), Problem> {
    Ok(app.write(community, draft)?)
}

#[tauri::command]
async fn try_writing_again(app: App<'_>, id: u64) -> Result<(), ()> {
    app.try_writing_again(id);
    Ok(())
}

#[tauri::command]
async fn dismiss_writing(app: App<'_>, id: u64) -> Result<(), ()> {
    app.dismiss_writing(id);
    Ok(())
}

#[tauri::command]
async fn activity(app: App<'_>) -> Result<Activity, Problem> {
    Ok(app.activity().await?)
}

#[tauri::command]
async fn pause(app: App<'_>, community: RecordId, paused: bool) -> Result<(), Problem> {
    wait(app, move |e| Ok(e.pause(community, paused)?)).await
}

#[tauri::command]
async fn rename(app: App<'_>, nickname: String) -> Result<(), Problem> {
    wait(app, move |e| Ok(e.rename(&nickname)?)).await
}

#[tauri::command]
async fn ways(app: App<'_>) -> Result<Ways, Problem> {
    wait(app, |e| Ok(e.ways())).await
}

#[tauri::command]
async fn keep_to(app: App<'_>, vpn: Option<String>) -> Result<(), Problem> {
    wait(app, move |e| Ok(e.keep_to(vpn)?)).await
}

#[tauri::command]
async fn finish_tour(app: App<'_>) -> Result<(), Problem> {
    wait(app, |e| Ok(e.finish_tour()?)).await
}

#[tauri::command]
async fn save_evidence(handle: AppHandle, app: App<'_>, what: What) -> Result<PathBuf, Problem> {
    let path = handle.path();
    // Not every Linux system names a folder for downloads.
    let folder = path.download_dir().or_else(|_| path.home_dir()).map_err(anyhow::Error::from)?;
    wait(app, move |e| Ok(e.save_evidence(&what, &folder.join("TorBoard evidence"))?)).await
}

/// Lets the owner pick a folder for the data, or looks at the usual one.
/// Nothing changes yet.
#[tauri::command]
async fn pick_data_folder(window: tauri::Window, app: App<'_>, usual: bool) -> Result<Option<Choice>, Problem> {
    wait(app, move |e| {
        if usual {
            return Ok(Some(e.consider_folder(None)?));
        }
        let picked = window.dialog().file().set_parent(&window).blocking_pick_folder();
        let Some(picked) = picked else { return Ok(None) };
        let picked = picked.into_path().map_err(anyhow::Error::from)?;
        Ok(Some(e.consider_folder(Some(&picked))?))
    })
    .await
}

/// Does what the owner agreed to, and starts the app again.
#[tauri::command]
async fn change_data_folder(
    handle: AppHandle,
    app: App<'_>,
    picked: Option<PathBuf>,
    filled: bool,
) -> Result<(), Problem> {
    app.change_folder(picked, filled).await?;
    handle.request_restart();
    Ok(())
}

#[tauri::command]
async fn show_folder(folder: PathBuf) -> Result<(), Problem> {
    tauri_plugin_opener::reveal_item_in_dir(folder).map_err(|error| {
        tracing::warn!(%error, "cannot show the folder");
        Problem {
            no_store: false,
            message: "This computer could not open the folder. You can find it yourself.".into(),
        }
    })
}

/// Answers whether to go on without the window. `None` keeps it open.
#[tauri::command]
async fn close(handle: AppHandle, app: App<'_>, stay: Option<bool>) -> Result<(), Problem> {
    let Some(stay) = stay else {
        app.keep_open();
        return Ok(());
    };
    wait(app, move |e| Ok(e.stay(stay)?)).await?;
    if stay {
        hide(&handle)
    } else {
        handle.exit(0)
    }
    Ok(())
}

#[tauri::command]
async fn stay(app: App<'_>, on: bool) -> Result<(), Problem> {
    wait(app, move |e| Ok(e.stay(on)?)).await
}

#[tauri::command]
async fn starts_with_computer(handle: AppHandle) -> Result<bool, Problem> {
    Ok(handle.autolaunch().is_enabled().map_err(anyhow::Error::from)?)
}

#[tauri::command]
async fn start_with_computer(handle: AppHandle, on: bool) -> Result<(), Problem> {
    let start = handle.autolaunch();
    Ok(if on { start.enable() } else { start.disable() }.map_err(anyhow::Error::from)?)
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        _ = window.show();
        _ = window.unminimize();
        _ = window.set_focus();
    }
}

fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        _ = window.hide();
    }
}

/// An icon near the clock. Some Linux desktops have no place for one, and
/// there starting TorBoard again shows the window.
fn add_icon(app: &tauri::App) -> tauri::Result<()> {
    let menu = MenuBuilder::new(app).text("open", "Open TorBoard").text("quit", "Quit TorBoard").build()?;
    let icon = TrayIconBuilder::new()
        .tooltip("TorBoard")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(not(windows)))
        .on_menu_event(|app, event| if event.id() == "open" { show(app) } else { app.exit(0) })
        .on_tray_icon_event(|icon, event| {
            let click = matches!(
                event,
                TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
            );
            if cfg!(windows) && click {
                show(icon.app_handle());
            }
        });
    match app.default_window_icon() {
        Some(image) => icon.icon(image.clone()),
        None => icon,
    }
    .build(app)?;
    Ok(())
}

/// `window.print()` does nothing in a Mac app.
#[tauri::command]
async fn print(window: tauri::WebviewWindow) -> Result<(), Problem> {
    Ok(window.print().map_err(anyhow::Error::from)?)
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
    if std::env::args().any(|a| a == TRY_PUZZLE) {
        let work = work::solve(b"try", 8, &AtomicBool::new(false)).expect("nothing cancels it");
        work::verify(b"try", &work, 8).expect("a solved puzzle passes");
        return;
    }

    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.menu(menu);
    // A second start shows the window of the first. With a folder of its own, a
    // copy is separate.
    let builder = if std::env::var_os("TORBOARD_HOME").is_some() {
        builder
    } else {
        builder.plugin(tauri_plugin_single_instance::init(|app, arguments, _| {
            if !arguments.iter().any(|a| a == IN_BACKGROUND) {
                show(app);
            }
        }))
    };
    let app = builder
        .plugin(tauri_plugin_autostart::Builder::new().arg(IN_BACKGROUND).build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            view,
            create_account,
            restore_account,
            words,
            confirm_backup,
            go_online,
            create_community,
            cancel_community,
            join_community,
            invite,
            invite_myself,
            main_topics,
            posts,
            whole,
            person,
            introduce,
            search,
            follow_post,
            follow_main_topic,
            follows_post,
            follows_main_topic,
            mark_read,
            notify,
            blocks,
            block,
            always_show,
            follow_list,
            explore,
            link_communities,
            write,
            try_writing_again,
            dismiss_writing,
            activity,
            pause,
            rename,
            ways,
            keep_to,
            print,
            close,
            stay,
            starts_with_computer,
            start_with_computer,
            save_evidence,
            show_folder,
            pick_data_folder,
            change_data_folder,
            finish_tour,
            updates::updates,
            updates::look_for_updates_automatically,
            updates::look_for_update,
            updates::install_update
        ])
        .setup(|app| {
            // The same variable as the command-line tool, so both can share a folder.
            let (place, problem) = match std::env::var_os("TORBOARD_HOME") {
                Some(folder) => (Place::fixed(folder.into()), None),
                None => {
                    let usual = app.path().app_local_data_dir()?;
                    match Place::find(usual.clone()) {
                        Ok(place) => (place, None),
                        Err(error) => (Place::fixed(usual), Some(format!("{error:#}"))),
                    }
                }
            };
            let changed = place.changed;
            let engine = Arc::new(Engine::new(place, Box::new(keys::System)));
            app.manage(engine.clone());
            let (watcher, handle) = (engine.clone(), app.handle().clone());
            tauri::async_runtime::spawn(async move { watcher.watch_news(|news| tell(&handle, news)).await });
            match problem {
                Some(problem) => engine.fail(problem),
                None => {
                    _ = tauri::async_runtime::spawn(async move {
                        engine.run(Connect { peers: always_on(), ..Default::default() }).await
                    })
                }
            }
            if let Err(error) = add_icon(app) {
                tracing::warn!(%error, "no icon near the clock");
            }
            // Changing the folder starts the app again in the same way.
            if changed || !std::env::args().any(|a| a == IN_BACKGROUND) {
                show(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                match app.state::<Arc<Engine>>().close() {
                    Closing::Quit => return,
                    Closing::Hide => hide(app),
                    Closing::Ask => {}
                }
                api.prevent_close();
            }
        })
        .build(tauri::generate_context!())
        .expect("the app's own settings are valid");
    app.run(|app, event| match event {
        RunEvent::Exit => {
            let engine = app.state::<Arc<Engine>>();
            tauri::async_runtime::block_on(engine.stop());
        }
        // Its icon in the Dock was clicked.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => show(app),
        _ => {}
    });
}
