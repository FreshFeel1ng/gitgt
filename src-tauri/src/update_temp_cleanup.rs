use std::{
    ffi::OsStr,
    fs, io,
    path::Path,
    time::{Duration, SystemTime},
};

#[cfg(target_os = "windows")]
const MINIMUM_TEMP_AGE: Duration = Duration::from_secs(15 * 60);
#[cfg(target_os = "windows")]
const MAX_TEMP_ENTRIES_PER_LAUNCH: usize = 16_384;

#[cfg(target_os = "windows")]
pub fn schedule(app_name: String) {
    // A newly installed version can start before the installer finishes. Retry once off the UI thread.
    drop(std::thread::spawn(move || {
        for retry in [false, true] {
            if retry {
                std::thread::sleep(MINIMUM_TEMP_AGE);
            }
            if let Err(error) = cleanup_stale_update_temp_dirs(&app_name) {
                eprintln!("Could not clean stale update installer files: {error}");
            }
        }
    }));
}

/// Removes old installer directories left in the OS temp folder by the Windows updater.
/// The Tauri updater exits the old process after launching the installer, so Rust destructors
/// for its temporary package paths do not run. Recent folders are left alone to avoid racing
/// an installer that is still finishing its work.
#[cfg(target_os = "windows")]
fn cleanup_stale_update_temp_dirs(app_name: &str) -> io::Result<usize> {
    // Fail closed if the running executable cannot be identified; cleanup must never risk
    // deleting the directory from which the current application is running.
    let current_exe = std::env::current_exe()?;
    cleanup_stale_update_temp_dirs_in(
        &std::env::temp_dir(),
        app_name,
        Some(&current_exe),
        SystemTime::now(),
        MINIMUM_TEMP_AGE,
        MAX_TEMP_ENTRIES_PER_LAUNCH,
    )
}

fn cleanup_stale_update_temp_dirs_in(
    temp_root: &Path,
    app_name: &str,
    current_exe: Option<&Path>,
    now: SystemTime,
    minimum_age: Duration,
    max_entries: usize,
) -> io::Result<usize> {
    let mut removed = 0;
    for entry in fs::read_dir(temp_root)?.take(max_entries) {
        let Ok(entry) = entry else { continue };
        let Some(installer) = installer_name(&entry.file_name(), app_name) else {
            continue;
        };

        let path = entry.path();
        if current_exe.is_some_and(|executable| executable.starts_with(&path)) {
            continue;
        }

        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        let file_type = metadata.file_type();
        if !file_type.is_dir() || file_type.is_symlink() {
            continue;
        }
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if !is_stale(modified, now, minimum_age) {
            continue;
        }

        // Tauri writes one NSIS installer. Never recurse into a matching but unrelated folder.
        let Ok(mut files) = fs::read_dir(&path) else {
            continue;
        };
        if let Some(file) = files.next() {
            let Ok(file) = file else { continue };
            if file.file_name() != OsStr::new(&installer)
                || files.next().is_some()
                || !file.file_type().is_ok_and(|kind| kind.is_file())
                || fs::remove_file(file.path()).is_err()
            {
                continue;
            }
        }
        drop(files);
        if fs::remove_dir(path).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

fn installer_name(name: &OsStr, app_name: &str) -> Option<String> {
    let rest = name.to_str()?.strip_prefix(app_name)?.strip_prefix('-')?;
    let (version, suffix) = rest.rsplit_once("-updater-")?;
    let mut fields = version
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.');
    let valid_version = (0..3).all(|_| {
        fields
            .next()
            .is_some_and(|part| part.parse::<u64>().is_ok())
    }) && fields.next().is_none()
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b".+-".contains(&byte));
    let valid_random_suffix =
        suffix.len() == 6 && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric());
    (valid_version && valid_random_suffix).then(|| format!("{app_name}-{version}-installer.exe"))
}

fn is_stale(modified: SystemTime, now: SystemTime, minimum_age: Duration) -> bool {
    now.duration_since(modified)
        .is_ok_and(|age| age >= minimum_age)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let id = NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "gitgt-updater-cleanup-test-{}-{id}",
                std::process::id()
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn recognizes_only_this_apps_tauri_updater_temp_names() {
        for name in [
            "GitGT-0.1.17-updater-aB12z9",
            "GitGT-0.1.17-beta.1+build-4-updater-aB12z9",
        ] {
            assert!(
                installer_name(OsStr::new(name), "GitGT").is_some(),
                "{name}"
            );
        }
        for name in [
            "OtherApp-0.1.17-updater-aB12z9",
            "GitGT Dev-0.1.17-updater-aB12z9",
            "GitGT-0.1.17-updater-",
            "GitGT-0.1.17-updater-archive",
            "GitGT-backup1-updater-aB12z9",
            "GitGT-not-a-version-updater-aB12z9",
            "GitGT-0.1.17-updater-folder with spaces",
            "GitGT-0.1.17-installer-aB12z9",
        ] {
            assert!(
                installer_name(OsStr::new(name), "GitGT").is_none(),
                "{name}"
            );
        }
    }

    #[test]
    fn cleanup_removes_only_stale_matching_directories_and_skips_the_running_app() {
        let temp = TestDir::new();
        let stale = temp.path().join("GitGT-0.1.15-updater-old123");
        let active = temp.path().join("GitGT-0.1.16-updater-live12");
        let unrelated = temp.path().join("OtherApp-0.1.15-updater-old123");
        fs::create_dir(&stale).unwrap();
        fs::create_dir(&active).unwrap();
        fs::create_dir(&unrelated).unwrap();
        fs::write(stale.join("GitGT-0.1.15-installer.exe"), b"stale").unwrap();

        let removed = cleanup_stale_update_temp_dirs_in(
            temp.path(),
            "GitGT",
            Some(&active.join("GitGT.exe")),
            SystemTime::now() + Duration::from_secs(1),
            Duration::ZERO,
            16,
        )
        .unwrap();

        assert_eq!(removed, 1);
        assert!(!stale.exists());
        assert!(active.exists());
        assert!(unrelated.exists());
    }

    #[test]
    fn cleanup_preserves_other_files_even_in_a_stale_matching_folder() {
        let temp = TestDir::new();
        for (suffix, files) in [
            ("mixed1", &["GitGT-0.1.15-installer.exe", "notes.txt"][..]),
            ("other1", &["OtherApp-0.1.15-installer.exe"][..]),
            ("other2", &["GitGT-0.1.16-installer.exe"][..]),
        ] {
            let path = temp.path().join(format!("GitGT-0.1.15-updater-{suffix}"));
            fs::create_dir(&path).unwrap();
            for file in files {
                fs::write(path.join(file), b"keep").unwrap();
            }
            let removed = cleanup_stale_update_temp_dirs_in(
                temp.path(),
                "GitGT",
                None,
                SystemTime::now() + Duration::from_secs(1),
                Duration::ZERO,
                16,
            )
            .unwrap();
            assert_eq!(removed, 0);
            for file in files {
                assert_eq!(fs::read(path.join(file)).unwrap(), b"keep");
            }
        }
    }

    #[test]
    fn cleanup_respects_age_and_scan_limits() {
        let modified = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
        let now = modified + Duration::from_secs(20);
        assert!(is_stale(modified, now, Duration::from_secs(20)));
        assert!(!is_stale(modified, now, Duration::from_secs(21)));
        assert!(!is_stale(now + Duration::from_secs(1), now, Duration::ZERO));

        let temp = TestDir::new();
        let candidate = temp.path().join("GitGT-0.1.15-updater-old123");
        fs::create_dir(&candidate).unwrap();
        let removed = cleanup_stale_update_temp_dirs_in(
            temp.path(),
            "GitGT",
            None,
            SystemTime::now() + Duration::from_secs(1),
            Duration::ZERO,
            0,
        )
        .unwrap();
        assert_eq!(removed, 0);
        assert!(candidate.exists());
    }
}
