//! Program paths that change with every update.

/// The last part of a path.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Paths are compared without case, as Windows does.
pub fn key(path: &str) -> String {
    path.to_lowercase()
}

/// Store apps live in `WindowsApps\Name_1.2.3.0_x64__publisher\…`, so their
/// path changes with every update. Two paths with the same result here belong
/// to the same app: the publisher part is a hash of the signing certificate's
/// subject and only Windows can write to that folder.
pub fn store_identity(path: &str) -> Option<String> {
    let lower = key(path);
    let marker = r"\program files\windowsapps\";
    let rest = &lower[lower.find(marker)? + marker.len()..];
    let (package, inner) = rest.split_once('\\')?;
    let mut parts = package.split('_');
    let name = parts.next()?;
    let publisher = package.rsplit_once("__")?.1;
    let version = parts.next()?;
    let looks_right = version.split('.').count() == 4 && !publisher.is_empty() && !name.is_empty();
    looks_right.then(|| format!("{name}_{publisher}\\{inner}"))
}

/// Some programs keep every version in a folder of its own, such as
/// `Chat\app-1.2.3\Chat.exe`. Two paths with the same result are versions of
/// one program. Any program can write there, so this must never carry an
/// allow rule over, only a block.
pub fn versioned_identity(path: &str) -> Option<String> {
    let lower = key(path);
    let mut parts: Vec<&str> = lower.split('\\').collect();
    let version = parts.iter().rposition(|p| {
        let number = p.strip_prefix("app-").or_else(|| p.strip_prefix('v')).unwrap_or(p);
        number.contains('.') && number.split('.').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })?;
    // At least a drive and a folder before it, and the file after it.
    if version < 2 || version + 1 >= parts.len() {
        return None;
    }
    parts[version] = "*";
    Some(parts.join("\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_app_keeps_identity_over_updates() {
        let a = store_identity(r"C:\Program Files\WindowsApps\Foo.Bar_1.2.3.0_x64__8wekyb3d8bbwe\App\foo.exe");
        let b = store_identity(r"c:\program files\windowsapps\Foo.Bar_2.0.0.0_x64__8wekyb3d8bbwe\App\Foo.exe");
        assert!(a.is_some());
        assert_eq!(a, b);
    }

    #[test]
    fn versions_in_folders_are_one_program() {
        let id = |s: &str| versioned_identity(s);
        let a = id(r"C:\Users\x\AppData\Local\Chat\app-1.0.9\Chat.exe");
        assert!(a.is_some());
        assert_eq!(a, id(r"c:\users\x\appdata\local\chat\app-1.0.10\chat.exe"));
        assert_ne!(a, id(r"C:\Users\x\AppData\Local\Chat\app-1.0.9\Other.exe"));
        assert_ne!(a, id(r"C:\Users\x\AppData\Local\Talk\app-1.0.9\Chat.exe"));
        assert_eq!(id(r"C:\Games\Foo\121.0.3\foo.exe"), id(r"C:\Games\Foo\122.1\foo.exe"));
        for none in [r"C:\Program Files\Foo\foo.exe", r"C:\1.2\foo.exe", r"C:\Foo\foo-1.2.exe", "", r"C:\a\v1.x\b.exe"] {
            assert_eq!(id(none), None, "{none}");
        }
    }

    #[test]
    fn other_publisher_or_file_is_another_program() {
        let a = store_identity(r"C:\Program Files\WindowsApps\Foo_1.2.3.0_x64__aaa\foo.exe");
        assert_ne!(a, store_identity(r"C:\Program Files\WindowsApps\Foo_1.2.3.0_x64__bbb\foo.exe"));
        assert_ne!(a, store_identity(r"C:\Program Files\WindowsApps\Foo_1.2.3.0_x64__aaa\bar.exe"));
        assert_eq!(None, store_identity(r"C:\Users\x\WindowsApps\Foo_1.2.3.0_x64__aaa\foo.exe"));
        assert_eq!(None, store_identity(r"C:\Program Files\Foo\foo.exe"));
    }
}
