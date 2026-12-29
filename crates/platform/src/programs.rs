//! Programs that are installed for this user, from the Start menu and desktop.

use crate::handle::{from_wide, wide};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// As in the Start menu.
    pub name: String,
    pub path: String,
}

/// Where a shortcut leads, and with which arguments.
fn target(link: &IShellLinkW, file: &IPersistFile, shortcut: &Path) -> Option<(String, String)> {
    let name = wide(shortcut.to_str()?);
    let (mut path, mut arguments) = ([0u16; 1024], [0u16; 1024]);
    // SAFETY: the name ends with a zero; the buffers know their length. The
    // link is only read, never searched for or repaired.
    unsafe {
        file.Load(PCWSTR(name.as_ptr()), STGM_READ).ok()?;
        link.GetPath(&mut path, std::ptr::null_mut(), 0).ok()?;
        let _ = link.GetArguments(&mut arguments);
    }
    Some((from_wide(&path), from_wide(&arguments)))
}

fn shortcuts(folder: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for e in entries.flatten() {
        let path = e.path();
        // A link to a folder could lead in a circle.
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() && depth > 0 {
            shortcuts(&path, depth - 1, out);
        } else if kind.is_file() && path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) && out.len() < 5000 {
            out.push(path);
        }
    }
}

/// Some programs start through `Update.exe --processStart Name.exe` and live in
/// a folder per version. Returns the newest one.
fn behind_updater(updater: &Path, arguments: &str) -> Option<PathBuf> {
    let name = arguments.split_once("--processStart")?.1.trim_start_matches([' ', '=']).trim();
    let name = match name.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => name.split(' ').next()?,
    };
    if name.is_empty() || name.contains(['\\', '/']) {
        return None;
    }
    let version = |p: &Path| -> Option<Vec<u32>> {
        p.file_name()?.to_str()?.strip_prefix("app-")?.split('.').map(|n| n.parse().ok()).collect()
    };
    let folders = std::fs::read_dir(updater.parent()?).ok()?.flatten().map(|e| e.path());
    folders.filter_map(|p| Some((version(&p)?, p.join(name)))).filter(|(_, p)| p.is_file()).max().map(|(_, p)| p)
}

/// Sorted by name. Uninstallers and parts of Windows are left out.
pub fn installed() -> Vec<Installed> {
    let folder = |variable: &str, rest: &str| std::env::var_os(variable).map(|v| Path::new(&v).join(rest));
    let mut links = Vec::new();
    for place in [
        folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs"),
        folder("ProgramData", r"Microsoft\Windows\Start Menu\Programs"),
        folder("USERPROFILE", "Desktop"),
        folder("PUBLIC", "Desktop"),
    ] {
        shortcuts(&place.unwrap_or_default(), 4, &mut links);
    }
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase() + "\\";
    let mut found: BTreeMap<String, Installed> = BTreeMap::new();
    // SAFETY: standard COM use. The matching CoUninitialize runs only if this
    // call counted, and all interfaces are released before it.
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Ok(link) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
            && let Ok(file) = link.cast::<IPersistFile>()
        {
            for shortcut in links {
                let Some((path, arguments)) = target(&link, &file, &shortcut) else { continue };
                let mut path = PathBuf::from(path);
                if path.file_name().is_some_and(|n| n.eq_ignore_ascii_case("update.exe")) {
                    path = behind_updater(&path, &arguments).unwrap_or(path);
                }
                let Some(text) = path.to_str().map(str::to_owned) else { continue };
                let (lower, name) = (text.to_lowercase(), shortcut.file_stem().unwrap_or_default().to_string_lossy().into_owned());
                let file_name = lower.rsplit('\\').next().unwrap_or_default();
                let removes = |s: &str| s.starts_with("unins") || s.contains("uninstall") || s.starts_with("remove ");
                // Files in this folder only start a Store app that lives
                // elsewhere, so a rule for them would do nothing.
                let stub = lower.contains(r"\microsoft\windowsapps\");
                if !lower.ends_with(".exe") || stub || lower.starts_with(&windows) || removes(file_name) || removes(&name.to_lowercase()) || !path.is_file() {
                    continue;
                }
                // Of several shortcuts to one program, the shortest name says it best.
                let entry = found.entry(lower).or_insert_with(|| Installed { name: name.clone(), path: text });
                if name.len() < entry.name.len() {
                    entry.name = name;
                }
            }
        }
        if init.is_ok() {
            CoUninitialize();
        }
    }
    let mut all: Vec<Installed> = found.into_values().collect();
    all.sort_by_key(|p| p.name.to_lowercase());
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_programs_once_and_no_uninstallers() {
        let all = installed();
        let mut paths: Vec<String> = all.iter().map(|p| p.path.to_lowercase()).collect();
        assert!(all.iter().all(|p| Path::new(&p.path).is_file() && !p.name.to_lowercase().contains("uninstall")));
        assert!(!paths.iter().any(|p| p.contains(r"\microsoft\windowsapps\")));
        paths.sort();
        paths.dedup();
        assert_eq!(paths.len(), all.len());
    }

    #[test]
    fn finds_the_newest_version_behind_an_updater() {
        let dir = std::env::temp_dir().join(format!("sluice-updater-{}", std::process::id()));
        for v in ["app-1.9.0", "app-1.10.0", "app-1.11.0", "packages"] {
            std::fs::create_dir_all(dir.join(v)).unwrap();
        }
        std::fs::write(dir.join(r"app-1.9.0\Chat.exe"), "").unwrap();
        std::fs::write(dir.join(r"app-1.10.0\Chat.exe"), "").unwrap();
        let updater = dir.join("Update.exe");
        for arguments in ["--processStart Chat.exe", "--processStart \"Chat.exe\" --other", "--processStart=Chat.exe"] {
            assert_eq!(behind_updater(&updater, arguments), Some(dir.join(r"app-1.10.0\Chat.exe")), "{arguments}");
        }
        for arguments in ["", "--processStart ..\\x.exe", "--processStart Other.exe", "--processStart"] {
            assert_eq!(behind_updater(&updater, arguments), None, "{arguments}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
