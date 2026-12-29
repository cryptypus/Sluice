//! Follows the service: tells the windows what changed, updates the tray and
//! opens the popup.

use crate::tray;
use sluice_ipc::{Client, Failure, FailureKind, Reply, Request, Revisions, Status};
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewWindow};

const WIDTH: f64 = 384.0;
const MARGIN: f64 = 12.0;

/// Programs whose popup was closed without an answer. They stay blocked and
/// stay in the waiting list, but do not pop up again.
#[derive(Default)]
pub struct Popups {
    closed: Mutex<HashSet<i64>>,
}

#[derive(Clone, serde::Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Service {
    Changed { revisions: Revisions },
    Lost { failure: Failure },
}

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            let failure = follow(&app).unwrap_err();
            tray::update(&app, None);
            let _ = app.emit("service", Service::Lost { failure });
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

fn unexpected() -> Failure {
    Failure { kind: FailureKind::Internal, message: "The service gave an unexpected answer.".into() }
}

/// Returns only when the connection is lost.
fn follow(app: &AppHandle) -> Result<std::convert::Infallible, Failure> {
    let mut client = Client::connect()?;
    let mut seen = Revisions::default();
    loop {
        let Reply::Changed(now) = client.call(Request::Wait { seen, timeout_ms: 30_000 })? else { return Err(unexpected()) };
        if now == seen {
            continue;
        }
        let _ = app.emit("service", Service::Changed { revisions: now });
        if now.status != seen.status {
            let Reply::Status(status) = client.call(Request::Status {})? else { return Err(unexpected()) };
            tray::update(app, Some(&status));
            popup(app, &mut client, &status)?;
        }
        seen = now;
        // A burst of changes becomes one update.
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn popup(app: &AppHandle, client: &mut Client, status: &Status) -> Result<(), Failure> {
    let popups = app.state::<Popups>();
    let waiting: HashSet<i64> = if status.waiting == 0 {
        HashSet::new()
    } else {
        let Reply::Waiting(list) = client.call(Request::Waiting {})? else { return Err(unexpected()) };
        list.iter().map(|w| w.program).collect()
    };
    let mut closed = popups.closed.lock().unwrap_or_else(|e| e.into_inner());
    // An answered program may ask again later.
    closed.retain(|id| waiting.contains(id));
    let wanted = waiting.iter().any(|id| !closed.contains(id));
    drop(closed);
    match (wanted, app.get_webview_window("popup")) {
        (true, None) => open(app),
        (false, Some(window)) => drop(window.close()),
        _ => {}
    }
    Ok(())
}

fn open(app: &AppHandle) {
    let built = crate::window(app, "popup", "index.html#popup")
        .title("Sluice asks")
        .inner_size(WIDTH, 260.0)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        // Never takes the keyboard away from what the user is doing.
        .focused(false)
        .focusable(false)
        // Shown once its content has a height.
        .visible(false)
        .build();
    if let Err(e) = built {
        eprintln!("The popup could not be opened: {e}");
    }
}

fn place(window: &WebviewWindow, height: f64) -> tauri::Result<()> {
    let Some(monitor) = window.primary_monitor()? else { return Ok(()) };
    let (area, scale) = (monitor.work_area(), monitor.scale_factor());
    let height = height.min(area.size.height as f64 / scale - 2.0 * MARGIN);
    window.set_size(LogicalSize::new(WIDTH, height))?;
    let x = area.position.x as f64 + area.size.width as f64 - (WIDTH + MARGIN) * scale;
    let y = area.position.y as f64 + area.size.height as f64 - (height + MARGIN) * scale;
    window.set_position(PhysicalPosition::new(x, y))
}

/// The popup tells how tall its content is.
#[tauri::command]
pub async fn popup_height(window: WebviewWindow, height: f64) {
    if window.label() == "popup" && height.is_finite() && place(&window, height.clamp(80.0, 2000.0)).is_ok() {
        let _ = window.show();
    }
}

/// Closes the popup. The programs in it stay blocked.
#[tauri::command]
pub async fn popup_close(app: AppHandle, programs: Vec<i64>) {
    app.state::<Popups>().closed.lock().unwrap_or_else(|e| e.into_inner()).extend(programs);
    if let Some(window) = app.get_webview_window("popup") {
        let _ = window.close();
    }
}
