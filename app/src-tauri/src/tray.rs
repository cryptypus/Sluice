use crate::link::{self, Link};
use sluice_core::Mode;
use sluice_ipc::{Failure, FailureKind, Request, Status};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

struct Items {
    mode: MenuItem<tauri::Wry>,
    pause: MenuItem<tauri::Wry>,
    allow: MenuItem<tauri::Wry>,
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str, enabled| MenuItem::with_id(app, id, text, enabled, None::<&str>);
    let mode = item("mode", "Connecting to the service", false)?;
    let open = item("open", "Open Sluice", true)?;
    let pause = item("pause", "Pause for 15 minutes", false)?;
    let allow = item("allow", "Allow everything", false)?;
    let quit = item("quit", "Close tray icon, keep protection on", true)?;
    let line = || PredefinedMenuItem::separator(app);
    let menu = Menu::with_items(app, &[&mode, &line()?, &open, &pause, &allow, &line()?, &quit])?;
    app.manage(Items { mode, pause, allow });

    TrayIconBuilder::with_id("tray")
        .icon(app.default_window_icon().expect("bundled icon").clone())
        .tooltip("Sluice")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                crate::show_main(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => crate::show_main(app),
            "pause" => change(app, |s| if s { Request::Resume {} } else { Request::Pause { minutes: 15 } }),
            "allow" => change(app, |_| Request::AllowEverything {}),
            "quit" => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

/// Sends a request, with administrator approval if the service wants it.
fn change(app: &AppHandle, request: impl FnOnce(bool) -> Request + Send + 'static) {
    let app = app.clone();
    std::thread::spawn(move || {
        let link = app.state::<Link>();
        let paused = matches!(link.call(Request::Status {}), Ok(sluice_ipc::Reply::Status(s)) if s.paused_until.is_some());
        let request = request(paused);
        let result = match link.call(request.clone()) {
            Err(Failure { kind: FailureKind::NeedsAdmin, .. }) => link::approve(&request),
            other => other.map(drop),
        };
        if let Err(f) = result {
            app.dialog().message(f.message).title("Sluice").kind(MessageDialogKind::Warning).blocking_show();
        }
    });
}

/// The state in words, as in the title bar of the app.
pub fn describe(status: Option<&Status>) -> String {
    let Some(s) = status else { return "Protection is off: the service is not running".into() };
    if s.paused_until.is_some() {
        return "Paused, all programs can connect".into();
    }
    if s.mode != Mode::Off && !s.protecting {
        return "Protection is off: the filters are missing".into();
    }
    match (s.mode, s.blocked_programs) {
        (Mode::Off, _) => "Not blocking anything".into(),
        (Mode::BlockChosen, 0) => "Blocking no programs".into(),
        (Mode::BlockChosen, 1) => "Blocking 1 program".into(),
        (Mode::BlockChosen, n) => format!("Blocking {n} programs"),
        (Mode::Ask, _) => "Asking about new programs".into(),
        (Mode::BlockAll, _) => "Only allowed programs can connect".into(),
    }
}

pub fn update(app: &AppHandle, status: Option<&Status>) {
    let text = describe(status);
    if let Some(tray) = app.tray_by_id("tray") {
        let _ = tray.set_tooltip(Some(format!("Sluice\n{text}")));
    }
    let items = app.state::<Items>();
    let _ = items.mode.set_text(&text);
    let paused = status.is_some_and(|s| s.paused_until.is_some());
    let _ = items.pause.set_text(if paused { "End pause" } else { "Pause for 15 minutes" });
    let _ = items.pause.set_enabled(status.is_some_and(|s| s.mode != Mode::Off));
    let _ = items.allow.set_enabled(status.is_some_and(|s| s.mode != Mode::Off));
}
