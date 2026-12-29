//! Installs, updates and removes the Windows service.

use anyhow::{Context, Result, bail, ensure};
use sluice_ipc::{Client, Reply, Request, SERVICE_NAME};
use sluice_platform::{system, wfp};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_service::service::*;
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

const SERVICE_FILE: &str = "sluice-service.exe";
/// Every program that an update replaces.
const FILES: &[&str] = &["sluice.exe", SERVICE_FILE, "sluice-rescue.exe", "sluice-app.exe"];
const PREVIOUS: &str = "previous";

fn manager(access: ServiceManagerAccess) -> Result<ServiceManager> {
    ServiceManager::local_computer(None::<&str>, access).context("The service manager cannot be opened. Run this as administrator.")
}

fn open(access: ServiceAccess) -> Result<Service> {
    manager(ServiceManagerAccess::CONNECT)?
        .open_service(SERVICE_NAME, access)
        .context("The Sluice service cannot be opened. Either it is not installed or this needs administrator rights.")
}

fn folder() -> Result<PathBuf> {
    Ok(std::env::current_exe()?.parent().context("own folder")?.to_owned())
}

pub fn install(manual: bool, scope: Option<&str>) -> Result<()> {
    let folder = folder()?;
    ensure!(
        manual || system::is_protected(&folder),
        "A service that starts with Windows must be installed in Program Files, where other programs cannot replace it."
    );
    let program = folder.join(SERVICE_FILE);
    ensure!(program.exists(), "{} is missing.", program.display());
    let info = ServiceInfo {
        name: SERVICE_NAME.into(),
        display_name: "Sluice firewall".into(),
        service_type: ServiceType::OWN_PROCESS,
        start_type: if manual { ServiceStartType::OnDemand } else { ServiceStartType::AutoStart },
        error_control: ServiceErrorControl::Normal,
        executable_path: program,
        launch_arguments: scope.map(|s| vec![OsString::from("--scope"), s.into()]).unwrap_or_default(),
        dependencies: vec![ServiceDependency::Service("BFE".into())],
        // Local system. See docs/architecture.md for why not less.
        account_name: None,
        account_password: None,
    };
    let manager = manager(ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE)?;
    let access = ServiceAccess::CHANGE_CONFIG | ServiceAccess::START | ServiceAccess::QUERY_STATUS;
    let service = match manager.open_service(SERVICE_NAME, access) {
        Ok(service) => {
            service.change_config(&info).context("The service cannot be changed")?;
            service
        }
        Err(_) => manager.create_service(&info, access).context("The service cannot be installed")?,
    };
    service.set_description("Blocks and allows network access per program. When it stops, all programs can connect.")?;
    let again = |s| ServiceAction { action_type: ServiceActionType::Restart, delay: Duration::from_secs(s) };
    let stay_stopped = ServiceAction { action_type: ServiceActionType::None, delay: Duration::ZERO };
    service.update_failure_actions(ServiceFailureActions {
        reset_period: ServiceFailureResetPeriod::After(Duration::from_secs(3600)),
        reboot_msg: None,
        command: None,
        actions: Some(vec![again(5), again(30), again(120), stay_stopped]),
    })?;
    // Also when the service reports an error itself instead of crashing.
    service.set_failure_actions_on_non_crash_failures(true)?;
    system::harden_service(SERVICE_NAME)?;
    Ok(())
}

pub fn state() -> Result<ServiceStatus> {
    Ok(open(ServiceAccess::QUERY_STATUS)?.query_status()?)
}

fn wait_for(service: &Service, state: ServiceState) -> Result<()> {
    let end = Instant::now() + Duration::from_secs(20);
    while service.query_status()?.current_state != state {
        ensure!(Instant::now() < end, "The service did not react within 20 seconds.");
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

pub fn start() -> Result<()> {
    let service = open(ServiceAccess::START | ServiceAccess::QUERY_STATUS)?;
    if service.query_status()?.current_state != ServiceState::Running {
        service.start::<&str>(&[]).context("The service cannot be started")?;
    }
    wait_for(&service, ServiceState::Running)
}

pub fn stop() -> Result<()> {
    let service = open(ServiceAccess::STOP | ServiceAccess::QUERY_STATUS)?;
    if service.query_status()?.current_state != ServiceState::Stopped {
        service.stop().context("The service cannot be stopped")?;
    }
    wait_for(&service, ServiceState::Stopped)
}

fn is_installed() -> bool {
    open(ServiceAccess::QUERY_STATUS).is_ok()
}

/// Stops the service, removes it, the filters and, unless wanted, the data.
pub fn uninstall(keep_data: bool) -> Result<()> {
    if is_installed() {
        stop()?;
        open(ServiceAccess::DELETE)?.delete().context("The service cannot be removed")?;
    }
    wfp::remove_everything()?;
    let data = data_folder();
    if !keep_data && data.exists() {
        ensure!(system::owned_by_admins(data.to_str().context("path")?)?, "{} belongs to somebody else and was left alone.", data.display());
        std::fs::remove_dir_all(&data).with_context(|| format!("{} cannot be deleted", data.display()))?;
    }
    Ok(())
}

fn data_folder() -> PathBuf {
    PathBuf::from(std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into())).join("Sluice")
}

/// Why the service stopped, if it left a note.
pub fn last_error() -> Option<String> {
    std::fs::read_to_string(data_folder().join("status").join("last-error.txt")).ok()
}

// ---- updates -----------------------------------------------------------

/// Before new files are copied: stop, and keep the old version.
pub fn before_update() -> Result<()> {
    if is_installed() {
        stop()?;
    }
    keep_previous(&folder()?)
}

/// After new files were copied: start and check. If the new version does not
/// answer, the old one is put back.
pub fn after_update() -> Result<()> {
    let folder = folder()?;
    let result = install(false, None).and_then(|()| start()).and_then(|()| answers());
    match result {
        Ok(()) => {
            forget_previous(&folder);
            Ok(())
        }
        Err(e) if folder.join(PREVIOUS).exists() => {
            let _ = stop();
            restore_previous(&folder)?;
            install(false, None)?;
            start()?;
            bail!("The new version did not start, so the old one is back. {e:#}")
        }
        Err(e) => Err(e),
    }
}

fn answers() -> Result<()> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        match Client::connect().and_then(|mut c| c.call(Request::Status {})) {
            Ok(Reply::Status(_)) => return Ok(()),
            Err(e) if Instant::now() >= end => bail!(e.message),
            _ => std::thread::sleep(Duration::from_millis(250)),
        }
    }
}

fn keep_previous(folder: &Path) -> Result<()> {
    let previous = folder.join(PREVIOUS);
    forget_previous(folder);
    if !folder.join(SERVICE_FILE).exists() {
        return Ok(());
    }
    std::fs::create_dir(&previous)?;
    for f in FILES.iter().filter(|f| folder.join(f).exists()) {
        std::fs::copy(folder.join(f), previous.join(f)).with_context(|| format!("{f} cannot be kept"))?;
    }
    Ok(())
}

fn restore_previous(folder: &Path) -> Result<()> {
    let previous = folder.join(PREVIOUS);
    for f in FILES.iter().filter(|f| previous.join(f).exists()) {
        let to = folder.join(f);
        // This program is running, and a running file can be renamed but not
        // overwritten.
        if to.exists() {
            let aside = folder.join(format!("{f}.failed"));
            let _ = std::fs::remove_file(&aside);
            std::fs::rename(&to, &aside)?;
        }
        std::fs::copy(previous.join(f), &to).with_context(|| format!("{f} cannot be restored"))?;
    }
    forget_previous(folder);
    Ok(())
}

fn forget_previous(folder: &Path) {
    let previous = folder.join(PREVIOUS);
    for f in FILES {
        let _ = std::fs::remove_file(previous.join(f));
        let _ = std::fs::remove_file(folder.join(format!("{f}.failed")));
    }
    let _ = std::fs::remove_dir(previous);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_update_brings_the_old_files_back() {
        let dir = std::env::temp_dir().join(format!("sluice-update-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        keep_previous(&dir).unwrap();
        assert!(!dir.join(PREVIOUS).exists(), "nothing to keep at a first install");
        for f in &FILES[..3] {
            std::fs::write(dir.join(f), format!("old {f}")).unwrap();
        }
        std::fs::write(dir.join("other.txt"), "mine").unwrap();
        keep_previous(&dir).unwrap();
        for f in FILES {
            std::fs::write(dir.join(f), "new").unwrap();
        }
        restore_previous(&dir).unwrap();
        for f in &FILES[..3] {
            assert_eq!(std::fs::read_to_string(dir.join(f)).unwrap(), format!("old {f}"));
        }
        assert!(!dir.join(PREVIOUS).exists() && dir.join("other.txt").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_program_files_counts_as_protected() {
        assert!(system::is_protected(Path::new(r"C:\Program Files\Sluice")));
        assert!(!system::is_protected(&std::env::temp_dir()));
    }
}
