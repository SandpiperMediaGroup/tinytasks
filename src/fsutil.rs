//! Replacing a file in one step, for the task list, settings and AI apps' MCP settings files.
//! The new text goes into a fresh temporary file beside the old one (never an existing file, so a
//! planted link or leftover can't redirect the write), takes over the old file's permissions, and
//! is swapped in whole. A link to a file keeps pointing where it did: the file it points to is
//! the one replaced.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

/// Writes `bytes` to `p` in one step. If anything fails, the old file is left as it was.
pub fn replace(p: &Path, bytes: &[u8]) -> io::Result<()> {
    let target = resolve(p)?;
    let existing = fs::metadata(&target).ok();
    let dir = match target.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    fs::create_dir_all(&dir)?;
    let (tmp, mut file) = create_temp(&dir, &target)?;
    let swapped = (|| {
        file.write_all(bytes)?;
        // The old file's permissions carry over (a private settings file stays private).
        #[cfg(unix)]
        if let Some(meta) = &existing { file.set_permissions(meta.permissions())?; }
        file.sync_all()?;
        drop(file);
        swap(&tmp, &target, existing.is_some())
    })();
    if swapped.is_err() {
        // Never delete the only good copy: if the list is gone (a replace that failed half way),
        // the new text stays in the temporary file beside it.
        if target.exists() || existing.is_none() { let _ = fs::remove_file(&tmp); }
    }
    swapped
}

/// The file to replace: `p` itself, or the file a link at `p` points to. Anything that isn't a
/// regular file (a folder, say) is refused rather than replaced.
fn resolve(p: &Path) -> io::Result<PathBuf> {
    match fs::symlink_metadata(p) {
        Ok(meta) if meta.file_type().is_symlink() => {
            let target = fs::canonicalize(p)?;
            if fs::metadata(&target)?.is_file() { Ok(target) } else { Err(not_a_file(p)) }
        }
        Ok(meta) if !meta.is_file() => Err(not_a_file(p)),
        _ => Ok(p.to_path_buf()),
    }
}

fn not_a_file(p: &Path) -> io::Error {
    io::Error::new(ErrorKind::InvalidInput, format!("{} isn't a regular file", p.display()))
}

/// A new, uniquely named file only this process can read, created exclusively.
fn create_temp(dir: &Path, target: &Path) -> io::Result<(PathBuf, fs::File)> {
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut tries = 0;
    loop {
        let tmp = dir.join(format!(".{name}.{}.tinytasks-tmp", uuid::Uuid::new_v4().simple()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&tmp) {
            Ok(file) => return Ok((tmp, file)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists && tries < 8 => tries += 1,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(not(windows))]
fn swap(tmp: &Path, target: &Path, _existed: bool) -> io::Result<()> {
    fs::rename(tmp, target)
}

/// On Windows, ReplaceFileW keeps the old file's security settings (ACLs) and attributes. Some
/// synced and network folders don't support it; those fall back to a plain rename. It's given a
/// backup name, so when it fails part way (Microsoft documents cases where the old file has
/// already been moved aside) the old list is never simply gone: either the new text takes its
/// place, or the old one is put back.
#[cfg(windows)]
fn swap(tmp: &Path, target: &Path, existed: bool) -> io::Result<()> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACEFILE_IGNORE_MERGE_ERRORS};
    if !existed { return fs::rename(tmp, target); }
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let backup = target.with_file_name(format!(".{name}.{}.tinytasks-bak", uuid::Uuid::new_v4().simple()));
    let replaced = unsafe {
        ReplaceFileW(&HSTRING::from(target.as_os_str()), &HSTRING::from(tmp.as_os_str()), &HSTRING::from(backup.as_os_str()),
            REPLACEFILE_IGNORE_MERGE_ERRORS, None, None)
    };
    let result = if replaced.is_ok() { Ok(()) } else { fs::rename(tmp, target) };
    finish_backup(target, &backup, result)
}

/// After a replace: the backup goes once the target holds the new text; if the target is
/// missing (the replace moved it aside and stopped), the backup is put back.
#[cfg_attr(not(windows), allow(dead_code))]
fn finish_backup(target: &Path, backup: &Path, result: io::Result<()>) -> io::Result<()> {
    match result {
        Ok(()) => { let _ = fs::remove_file(backup); Ok(()) }
        Err(e) => {
            if !target.exists() && backup.exists() { fs::rename(backup, target)?; }
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_replace_puts_the_old_list_back() {
        let dir = folder("backup");
        let (p, bak) = (dir.join("tasks.md"), dir.join(".tasks.md.x.tinytasks-bak"));
        // The replace moved the old file aside and then failed.
        fs::write(&bak, "old\n").unwrap();
        assert!(finish_backup(&p, &bak, Err(io::Error::other("failed"))).is_err());
        assert_eq!(fs::read_to_string(&p).unwrap(), "old\n");
        assert!(!bak.exists());
        // A replace that worked drops the backup.
        fs::write(&bak, "old\n").unwrap();
        finish_backup(&p, &bak, Ok(())).unwrap();
        assert!(!bak.exists());
        fs::remove_dir_all(dir).unwrap();
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tinytasks-fsutil-{name}-{}", uuid::Uuid::new_v4().simple()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tinytasks-tmp")).collect()
    }

    #[test]
    fn replaces_whole_and_leaves_no_temporary_files() {
        let dir = folder("basic");
        let p = dir.join("tasks.md");
        replace(&p, b"one\n").unwrap();
        replace(&p, b"two\n").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "two\n");
        assert!(leftovers(&dir).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_old_temporary_file_is_never_written_through() {
        let dir = folder("collision");
        let p = dir.join("tasks.md");
        let victim = dir.join("victim.txt");
        fs::write(&victim, "keep me").unwrap();
        // The name older versions used, planted as a file another process owns.
        let old_tmp = dir.join(".tasks.md.tinytasks-tmp");
        fs::write(&old_tmp, "someone else's").unwrap();
        replace(&p, b"tasks\n").unwrap();
        assert_eq!(fs::read_to_string(&old_tmp).unwrap(), "someone else's");
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep me");
        assert_eq!(fs::read_to_string(&p).unwrap(), "tasks\n");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn refuses_to_replace_a_folder() {
        let dir = folder("folder");
        let p = dir.join("tasks.md");
        fs::create_dir(&p).unwrap();
        assert!(replace(&p, b"x").is_err());
        assert!(p.is_dir());
        assert!(leftovers(&dir).is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn keeps_permissions_and_links() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = folder("perms");
        let private = dir.join("config.json");
        fs::write(&private, "{}").unwrap();
        fs::set_permissions(&private, fs::Permissions::from_mode(0o600)).unwrap();
        replace(&private, b"{\"a\":1}").unwrap();
        assert_eq!(fs::metadata(&private).unwrap().permissions().mode() & 0o777, 0o600);
        let shared = dir.join("shared.md");
        fs::write(&shared, "x").unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o640)).unwrap();
        replace(&shared, b"y").unwrap();
        assert_eq!(fs::metadata(&shared).unwrap().permissions().mode() & 0o777, 0o640);
        // A brand-new file is private to the user.
        let fresh = dir.join("fresh.md");
        replace(&fresh, b"z").unwrap();
        assert_eq!(fs::metadata(&fresh).unwrap().permissions().mode() & 0o777, 0o600);
        // A linked settings file stays a link; the file it points to gets the new text.
        let link = dir.join("link.json");
        symlink(&private, &link).unwrap();
        replace(&link, b"{\"b\":2}").unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
        assert_eq!(fs::read_to_string(&private).unwrap(), "{\"b\":2}");
        fs::remove_dir_all(dir).unwrap();
    }
}
