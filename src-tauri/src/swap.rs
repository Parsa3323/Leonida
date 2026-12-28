//! Puts new files in the place of the installed ones, for small updates on
//! Windows, which have no installer to run. A program that's running can't be
//! deleted there, but it can be moved aside.

use std::io::{Error, Result};
use std::path::{Path, PathBuf};

/// The new files wait here, and the old ones go there until the next start.
const NEW: &str = ".update-new";
const OLD: &str = ".update-old";

/// Unpack the new files next to the installed ones, which stay as they are.
pub fn stage(dir: &Path, tar: &[u8]) -> Result<()> {
    clean(dir);
    let to = dir.join(NEW);
    std::fs::create_dir(&to)?;
    let unpacked = tar::Archive::new(tar).unpack(&to);
    if unpacked.is_err() {
        clean(dir);
    }
    unpacked
}

/// What's left of an update that's over.
pub fn clean(dir: &Path) {
    clean_new(dir);
    clean_old(dir);
}

/// New files that were never put in place.
pub fn clean_new(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.join(NEW));
}

/// The files from before, once nothing runs from there any more.
pub fn clean_old(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir.join(OLD));
}

fn list(dir: &Path, under: &Path, all: &mut Vec<PathBuf>) -> Result<()> {
    for f in std::fs::read_dir(dir.join(under))? {
        let f = f?;
        let name = under.join(f.file_name());
        if f.file_type()?.is_dir() {
            list(dir, &name, all)?;
        } else {
            all.push(name);
        }
    }
    Ok(())
}

/// Move the staged files in and the old ones out, `before` being all of
/// those. When one can't be moved, everything goes back to how it was.
pub fn put(dir: &Path, before: &[String]) -> Result<()> {
    let (new, old) = (dir.join(NEW), dir.join(OLD));
    let mut files = Vec::new();
    list(&new, Path::new(""), &mut files)?;
    if files.is_empty() {
        return Err(Error::other("There's no update"));
    }
    let gone = before
        .iter()
        .map(PathBuf::from)
        .filter(|f| !files.contains(f))
        .collect::<Vec<_>>();
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut go = |from: PathBuf, to: PathBuf| {
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::rename(&from, &to)?;
        moved.push((from, to));
        Ok::<_, Error>(())
    };
    let done: Result<()> = files.iter().chain(&gone).try_for_each(|f| {
        if dir.join(f).exists() {
            go(dir.join(f), old.join(f))?;
        }
        if new.join(f).exists() {
            go(new.join(f), dir.join(f))?;
        }
        Ok(())
    });
    if done.is_err() {
        for (from, to) in moved.iter().rev() {
            let _ = std::fs::rename(to, from);
        }
        clean(dir);
    }
    done
}

/// Windows' list of installed apps shows the new version too.
#[cfg(windows)]
pub fn tell_windows(dir: &Path, version: &str) {
    use winreg::{RegKey, enums::*};
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Leonida",
        KEY_READ | KEY_WRITE,
    ) else {
        return;
    };
    let at: String = key.get_value("InstallLocation").unwrap_or_default();
    if Path::new(at.trim_matches('"')) == dir {
        let _ = key.set_value("DisplayVersion", &version);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tar(files: &[(&str, &str)]) -> Vec<u8> {
        let mut t = tar::Builder::new(Vec::new());
        for (name, text) in files {
            let mut h = tar::Header::new_gnu();
            h.set_size(text.len() as u64);
            h.set_mode(0o755);
            h.set_cksum();
            t.append_data(&mut h, name, text.as_bytes()).unwrap();
        }
        t.into_inner().unwrap()
    }

    #[test]
    fn swaps_all_files_or_none() {
        let dir = std::env::temp_dir().join(format!("leonida-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default();
        let before = ["a", "gone", "sub/b"].map(String::from);
        for f in &before {
            std::fs::write(dir.join(f), "old").unwrap();
        }
        std::fs::write(dir.join("theirs"), "kept").unwrap();

        stage(
            &dir,
            &tar(&[("a", "new"), ("sub/b", "new"), ("more/c", "new")]),
        )
        .unwrap();
        assert_eq!(read("a"), "old");
        put(&dir, &before).unwrap();
        assert_eq!(
            (read("a"), read("sub/b"), read("more/c")),
            ("new".into(), "new".into(), "new".into())
        );
        assert!(!dir.join("gone").exists());
        clean(&dir);
        assert!(!dir.join(OLD).exists() && !dir.join(NEW).exists());

        // A folder where a file has to go: nothing changes.
        stage(&dir, &tar(&[("a", "newer"), ("theirs/x", "newer")])).unwrap();
        assert!(put(&dir, &["a".into()]).is_err());
        assert_eq!((read("a"), read("theirs")), ("new".into(), "kept".into()));
        assert!(put(&dir, &[]).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
