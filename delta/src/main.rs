//! Makes a delta between two releases.
//!
//! leonida-delta zip old.apk new.apk out.delta
//! leonida-delta file old.AppImage new.AppImage out.delta
//! leonida-delta files old-folder new.tar out.delta

use leonida_delta::{Kind, joined, make, plain};
use std::path::Path;

fn list(dir: &Path, under: &str, all: &mut Vec<String>) -> std::io::Result<()> {
    for f in std::fs::read_dir(dir)? {
        let f = f?;
        let name = format!("{under}{}", f.file_name().to_string_lossy());
        let kind = f.file_type()?;
        if kind.is_dir() {
            list(&f.path(), &format!("{name}/"), all)?;
        } else if kind.is_file() {
            all.push(name);
        }
    }
    Ok(())
}

fn main() -> std::io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [kind, old, new, out] = &args[..] else {
        eprintln!("Usage: leonida-delta zip|file|files old new out");
        std::process::exit(2);
    };
    let new = std::fs::read(new)?;
    let mut files = Vec::new();
    let (kind, before) = match kind.as_str() {
        "zip" => {
            let mut all = Vec::new();
            plain(&std::fs::read(old)?, &mut all)?;
            (Kind::Zip, all)
        }
        "file" => (Kind::File, std::fs::read(old)?),
        _ => {
            list(Path::new(old), "", &mut files)?;
            files.sort();
            (Kind::Files, joined(Path::new(old), &files)?)
        }
    };
    let delta = make::delta(kind, files, &before, &new)?;
    println!("{} bytes instead of {}", delta.len(), new.len());
    std::fs::write(out, delta)
}
