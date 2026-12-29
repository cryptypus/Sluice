//! sluice-service              started by Windows
//! sluice-service console …    for tests: runs in a console window and only
//!                             ever touches programs in the --scope folder

use sluice_platform::pipe::Signal;
use sluice_service::run::{Options, data_folder, run};
use std::ffi::OsString;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows_service::service::*;
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};

fn main() -> ExitCode {
    sluice_platform::system::restrict_library_search();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "console") {
        return console(&args[1..]);
    }
    match service_dispatcher::start(sluice_ipc::SERVICE_NAME, ffi_service_main) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => {
            eprintln!("This program is started by Windows as a service. Use \"sluice service\" to install or start it.");
            ExitCode::from(2)
        }
    }
}

fn option(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn console(args: &[String]) -> ExitCode {
    let (Some(data), Some(pipe), Some(scope)) = (option(args, "--data"), option(args, "--pipe"), option(args, "--scope")) else {
        eprintln!("sluice-service console --data <folder> --pipe <name> --scope <folder>");
        return ExitCode::from(2);
    };
    let stop = Signal::new().expect("event");
    // Ends when standard input is closed or a line is entered.
    let on_input = stop.clone();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_line(&mut String::new());
        on_input.set();
    });
    let options = Options { data: data.into(), secure: false, pipe, scope: Some(scope), demo: false };
    // Without filters there is nothing that a scope would have to protect.
    let options = if cfg!(feature = "dev") && args.iter().any(|a| a == "--demo") { Options { scope: None, demo: true, ..options } } else { options };
    match run(options, stop, Arc::default()) {
        Ok(_) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::from(1)
        }
    }
}

define_windows_service!(ffi_service_main, service_main);

fn service_main(_: Vec<OsString>) {
    let Ok(stop) = Signal::new() else { return };
    let resumed = Arc::new(AtomicBool::new(false));
    let (on_stop, on_resume) = (stop.clone(), resumed.clone());
    let handler = move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            on_stop.set();
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::PowerEvent(PowerEventParam::ResumeAutomatic | PowerEventParam::ResumeSuspend) => {
            on_resume.store(true, Ordering::Relaxed);
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::PowerEvent(_) | ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    };
    let Ok(handle) = service_control_handler::register(sluice_ipc::SERVICE_NAME, handler) else { return };
    let report = |state, exit_code| {
        let accepts = ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN | ServiceControlAccept::POWER_EVENT;
        let _ = handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: if state == ServiceState::Running { accepts } else { ServiceControlAccept::empty() },
            exit_code,
            checkpoint: 0,
            wait_hint: Duration::from_secs(10),
            process_id: None,
        });
    };
    report(ServiceState::Running, ServiceExitCode::NO_ERROR);
    // The start arguments are part of the service's command line, which only
    // administrators can change.
    let args: Vec<String> = std::env::args().collect();
    let options = Options {
        data: data_folder(),
        secure: true,
        pipe: sluice_ipc::PIPE_NAME.into(),
        scope: option(&args, "--scope"),
        demo: false,
    };
    match run(options, stop, resumed) {
        Ok(false) => report(ServiceState::Stopped, ServiceExitCode::NO_ERROR),
        // Reported as an error, so Windows starts the service again.
        Ok(true) => report(ServiceState::Stopped, ServiceExitCode::ServiceSpecific(2)),
        Err(_) => report(ServiceState::Stopped, ServiceExitCode::ServiceSpecific(1)),
    }
}
