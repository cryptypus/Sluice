#![windows_subsystem = "windows"]

mod icons;
mod link;
mod tray;
mod watch;

use link::Link;
use sluice_ipc::{Failure, FailureKind, Reply, Request};
use std::path::PathBuf;
use tauri::{AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;

type Answer<T> = Result<T, Failure>;

fn problem(message: impl ToString) -> Failure {
    Failure { kind: FailureKind::Internal, message: message.to_string() }
}

/// Runs work that waits, away from the window's thread.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Answer<T> + Send + 'static) -> Answer<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(problem)?
}

#[tauri::command]
async fn request(app: AppHandle, request: Request) -> Answer<Reply> {
    blocking(move || app.state::<Link>().call(request)).await
}

/// The same request again, after the Windows prompt for administrators.
#[tauri::command]
async fn approve(request: Request) -> Answer<()> {
    blocking(move || link::approve(&request)).await
}

/// Imports a rules file. The elevated command reads the file itself, because
/// it can be too long for a command line.
#[tauri::command]
async fn approve_import(path: PathBuf) -> Answer<()> {
    blocking(move || link::elevated(&["import", path.to_str().ok_or_else(|| problem("The file name is not valid."))?])).await
}

#[tauri::command]
async fn restart_service(app: AppHandle) -> Answer<()> {
    blocking(move || app.state::<Link>().restart_service()).await
}

#[tauri::command]
async fn service_state() -> Answer<link::ServiceState> {
    blocking(link::service_state).await
}

#[tauri::command]
async fn icon(path: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || icons::data_url(&path)).await.ok().flatten()
}

/// Shows the file in Explorer.
#[tauri::command]
async fn show_file(path: String) -> Answer<()> {
    blocking(move || {
        if !std::path::Path::new(&path).exists() {
            return Err(problem("The file does not exist any more."));
        }
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        std::process::Command::new(format!(r"{windows}\explorer.exe"))
            .arg("/select,")
            .arg(&path)
            .spawn()
            .map(drop)
            .map_err(|e| problem(format!("Explorer could not be started: {e}")))
    })
    .await
}

/// Asks where to save and writes the file. Returns None if the user cancels.
#[tauri::command]
async fn save_text(app: AppHandle, name: String, text: String) -> Answer<Option<String>> {
    blocking(move || {
        let Some(path) = app.dialog().file().set_file_name(name).blocking_save_file() else { return Ok(None) };
        let path = path.into_path().map_err(problem)?;
        std::fs::write(&path, text).map_err(|e| problem(format!("{} could not be written: {e}", path.display())))?;
        Ok(Some(path.display().to_string()))
    })
    .await
}

#[derive(serde::Serialize)]
struct TextFile {
    path: PathBuf,
    name: String,
    text: String,
}

#[tauri::command]
async fn open_text(app: AppHandle, kind: String, extensions: Vec<String>) -> Answer<Option<TextFile>> {
    blocking(move || {
        let extensions: Vec<&str> = extensions.iter().map(String::as_str).collect();
        let Some(path) = app.dialog().file().add_filter(kind, &extensions).blocking_pick_file() else { return Ok(None) };
        let path = path.into_path().map_err(problem)?;
        let text = std::fs::read_to_string(&path).map_err(|e| problem(format!("{} could not be read: {e}", path.display())))?;
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(Some(TextFile { path, name, text }))
    })
    .await
}

#[tauri::command]
async fn pick_program(app: AppHandle) -> Option<PathBuf> {
    let work = move || app.dialog().file().add_filter("Programs", &["exe"]).blocking_pick_file();
    tauri::async_runtime::spawn_blocking(work).await.ok().flatten()?.into_path().ok()
}

#[derive(serde::Serialize)]
struct InstalledProgram {
    name: String,
    path: String,
}

/// What this user finds in the Start menu and on the desktop.
#[tauri::command]
async fn installed_programs() -> Vec<InstalledProgram> {
    // Pictures taken in tests must not show what somebody has installed.
    let shown = |p: &sluice_platform::programs::Installed| web_data().is_none() || p.path.contains(r"\Microsoft");
    let work = move || sluice_platform::programs::installed().into_iter().filter(shown).map(|p| InstalledProgram { name: p.name, path: p.path }).collect();
    tauri::async_runtime::spawn_blocking(work).await.unwrap_or_default()
}

/// Opens the main window, or brings it to the front.
#[tauri::command]
async fn open_main(app: AppHandle) {
    show_main(&app);
}

/// Where the web view keeps its files. Tests use a folder of their own.
fn web_data() -> Option<PathBuf> {
    if cfg!(feature = "dev") { std::env::var_os("SLUICE_DEV_DATA").map(PathBuf::from) } else { None }
}

/// A window with what all our windows have in common.
fn window<'a>(app: &'a AppHandle, label: &str, page: &str) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into())).decorations(false);
    match web_data() {
        Some(folder) => builder.data_directory(folder),
        None => builder,
    }
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let built = window(app, "main", "index.html")
        .title("Sluice")
        .inner_size(1240.0, 760.0)
        .min_inner_size(720.0, 480.0)
        .shadow(true)
        .zoom_hotkeys_enabled(true)
        .center()
        .build();
    if let Err(e) = built {
        eprintln!("The window could not be opened: {e}");
    }
}

fn main() {
    // The service trusts this program, so nobody may steer it from outside.
    // Tests do exactly that.
    if web_data().is_none() {
        sluice_platform::system::ignore_web_view_settings();
    }
    sluice_platform::system::restrict_library_search();
    let in_tray = std::env::args().any(|a| a == "--tray");
    let mut builder = tauri::Builder::default();
    // A test must not hand over to an installed Sluice that is running.
    if web_data().is_none() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            // Called on a thread that must not wait for the window.
            let app = app.clone();
            std::thread::spawn(move || show_main(&app));
        }));
    }
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .manage(Link::default())
        .manage(watch::Popups::default())
        .invoke_handler(tauri::generate_handler![
            request,
            approve,
            approve_import,
            restart_service,
            service_state,
            icon,
            show_file,
            save_text,
            open_text,
            pick_program,
            installed_programs,
            open_main,
            watch::popup_height,
            watch::popup_close,
        ])
        .setup(move |app| {
            tray::create(app.handle())?;
            watch::start(app.handle().clone());
            if !in_tray {
                show_main(app.handle());
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the app could not start");
    app.run(|_, event| {
        // Closing the last window leaves the tray running. Only "Quit" in the
        // tray ends the app, and that comes with a code.
        if let RunEvent::ExitRequested { code: None, api, .. } = event {
            api.prevent_exit();
        }
    });
}
