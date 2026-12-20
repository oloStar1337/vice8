//! All writes are staged beside their destination. Never empty the live tree.
use std::{
    fs,
    io::{self, Read},
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const LIMIT: u64 = 2 * 1024 * 1024 * 1024;

pub fn id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    format!(
        "{}-{}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}
struct Scratch(PathBuf);
impl Scratch {
    fn new(parent: &Path) -> Result<Self> {
        let dir = parent.join(format!(".vice8-stage-{}", id()));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn ordinary(path: &Path) -> Result<fs::Metadata> {
    let m = fs::symlink_metadata(path)?;
    if m.file_attributes() & 0x400 != 0 {
        return Err("Save tree contains a link or junction".into());
    }
    Ok(m)
}
fn files(root: &Path) -> Result<Vec<PathBuf>> {
    ordinary(root)?;
    let mut list = Vec::new();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for e in fs::read_dir(dir)? {
            let path = e?.path();
            let m = ordinary(&path)?;
            if m.is_dir() {
                dirs.push(path)
            } else if m.is_file() {
                list.push(path.strip_prefix(root)?.to_owned())
            }
        }
    }
    list.sort();
    Ok(list)
}
fn unpack(path: &Path, out: &Path) -> Result<Vec<PathBuf>> {
    let mut zip = ZipArchive::new(fs::File::open(path)?)?;
    if zip.len() > 16384 {
        return Err("Too many files in save archive".into());
    }
    let mut left = LIMIT;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name().replace('\\', "/");
        if name.contains(':')
            || name.split('/').any(|v| v.ends_with(['.', ' ']))
            || !Path::new(&name)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
            || entry.is_symlink()
        {
            return Err("Invalid save archive path".into());
        }
        if entry.is_dir() {
            continue;
        }
        let target = out.join(&name);
        fs::create_dir_all(target.parent().ok_or("Missing parent")?)?;
        let mut dst = fs::File::create_new(target)?;
        let size = entry.size();
        if size > left || io::copy(&mut entry.by_ref().take(size + 1), &mut dst)? != size {
            return Err("Invalid save archive size".into());
        }
        left -= size;
    }
    let paths = files(out)?;
    if paths.is_empty() {
        return Err("Empty save archive".into());
    }
    Ok(paths)
}
fn container(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    n.starts_with("PLAYER~")
        || n.starts_with("SETTINGSPROFILESETTINGS~")
        || (n.starts_with("SARC")
            && n.get(4..8)
                .is_some_and(|s| s.bytes().all(|b| b.is_ascii_digit())))
}
fn has_slots(root: &Path, paths: &[PathBuf]) -> bool {
    paths.iter().any(|p| {
        p.iter()
            .nth(2)
            .and_then(|v| v.to_str())
            .is_some_and(container)
            && p.iter().count() >= 4
            && fs::metadata(root.join(p)).is_ok_and(|m| m.len() > 0)
    })
}
pub fn backup(live: &Path, backups: &Path, label: &str) -> Result<String> {
    let paths = files(live)?;
    if !has_slots(live, &paths) {
        return Err("No valid save containers to back up".into());
    }
    fs::create_dir_all(backups)?;
    let temp = Scratch::new(backups)?;
    let archive = temp.0.join("pending.zip");
    let mut zip = ZipWriter::new(fs::File::create_new(&archive)?);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for rel in &paths {
        zip.start_file(
            rel.to_str().ok_or("Invalid save name")?.replace('\\', "/"),
            options,
        )?;
        io::copy(&mut fs::File::open(live.join(rel))?, &mut zip)?;
    }
    zip.finish()?.sync_all()?;
    let check = temp.0.join("verify");
    fs::create_dir(&check)?;
    if unpack(&archive, &check)? != paths || files(live)? != paths {
        return Err("Backup file list changed".into());
    }
    for rel in paths {
        if fs::read(check.join(&rel))? != fs::read(live.join(&rel))? {
            return Err("Backup verification failed".into());
        }
    }
    let name = format!("{}-{}.zip", label, id());
    fs::rename(archive, backups.join(&name))?;
    Ok(name)
}
fn install(live: &Path, staged: &Path, old: &Path) -> Result<()> {
    let had = live.try_exists()?;
    if had {
        fs::rename(live, old)?;
    }
    if let Err(e) = fs::rename(staged, live) {
        if had && let Err(rollback) = fs::rename(old, live) {
            return Err(format!(
                "Restore failed: {e}. Original saved at {} ({rollback})",
                old.display()
            )
            .into());
        }
        return Err(e.into());
    }
    if had {
        let _ = fs::remove_dir_all(old);
    }
    Ok(())
}
pub fn apply(
    live: &Path,
    backups: &Path,
    archive: &Path,
    import: bool,
    busy: impl Fn() -> bool,
) -> Result<()> {
    let parent = live.parent().ok_or("Missing save parent")?;
    fs::create_dir_all(parent)?;
    let temp = Scratch::new(parent)?;
    let input = temp.0.join("input");
    fs::create_dir(&input)?;
    let paths = unpack(archive, &input)?;
    let had = live.try_exists()?;
    let existing = if had { files(live)? } else { vec![] };
    let staged = if import {
        let merged = temp.0.join("merged");
        fs::create_dir(&merged)?;
        for rel in &existing {
            let target = merged.join(rel);
            fs::create_dir_all(target.parent().unwrap())?;
            fs::copy(live.join(rel), target)?;
        }
        let dest = super::find_save_slot_root(&merged).unwrap_or_else(|| {
            merged
                .join("0009000000000001")
                .join("00000000-0000-0000-0000-00007952987a")
        });
        fs::create_dir_all(&dest)?;
        let mut found = std::collections::BTreeMap::new();
        for rel in &paths {
            if fs::metadata(input.join(rel))?.len() == 0 {
                continue;
            }
            if let Some(slot) = rel.ancestors().skip(1).find(|p| {
                p.file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(container)
            }) {
                let key = slot
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                if let Some(prev) = found.insert(key, slot)
                    && prev != slot
                {
                    return Err("Ambiguous save slots in ZIP".into());
                }
            }
        }
        if found.is_empty() {
            return Err("No save slots in ZIP".into());
        }
        for slot in found.values() {
            let to = dest.join(slot.file_name().unwrap());
            if to.try_exists()? {
                fs::remove_dir_all(&to)?
            }
            fs::rename(input.join(slot), to)?;
        }
        merged
    } else {
        if !has_slots(&input, &paths) {
            return Err("Invalid backup layout".into());
        }
        input
    };
    if busy() {
        return Err("Close the game first".into());
    }
    if !existing.is_empty() {
        backup(
            live,
            backups,
            if import {
                "auto-before-import"
            } else {
                "auto-before-restore"
            },
        )?;
    }
    if busy() || had != live.try_exists()? || (had && files(live)? != existing) {
        return Err("Saves changed during operation".into());
    }
    install(
        live,
        &staged,
        &parent.join(format!(".vice8-original-{}", id())),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    const SLOT: &str = "0009000000000001/00000000-0000-0000-0000-00007952987a/SARC0001~slot/data";
    #[test]
    fn backup_restore_import_and_failures() -> Result<()> {
        let temp = Scratch::new(&std::env::temp_dir())?;
        let ini = temp.0.join("options.ini");
        fs::write(&ini, "before")?;
        assert!(super::super::write_pair(&ini, &temp.0, "after", "bad").is_err());
        assert_eq!(fs::read_to_string(&ini)?, "before");
        let live = temp.0.join("saves");
        let back = temp.0.join("копии");
        let file = live.join(SLOT);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(&file, b"first")?;
        let archive = back.join(backup(&live, &back, "test")?);
        fs::write(&file, b"second")?;
        let blocked = temp.0.join("blocked");
        fs::write(&blocked, b"invalid")?;
        for import in [false, true] {
            assert!(apply(&live, &blocked, &archive, import, || false).is_err());
            assert!(apply(&live, &back, &blocked, import, || false).is_err());
            assert!(apply(&live, &back, &archive, import, || true).is_err());
            assert_eq!(fs::read(&file)?, b"second");
        }
        let other = file
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("Player~other/data");
        fs::create_dir_all(other.parent().unwrap())?;
        fs::write(&other, b"other")?;
        apply(&live, &back, &archive, true, || false)?;
        assert_eq!(fs::read(&file)?, b"first");
        assert_eq!(fs::read(&other)?, b"other");
        apply(&live, &back, &archive, false, || false)?;
        assert!(!other.exists());
        let auto = fs::read_dir(&back)?
            .flatten()
            .find(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("auto-before-import")
            })
            .unwrap()
            .path();
        apply(&live, &back, &auto, false, || false)?;
        assert_eq!(fs::read(&file)?, b"second");
        assert!(install(&live, &temp.0.join("missing"), &temp.0.join("old")).is_err());
        assert_eq!(fs::read(&file)?, b"second");
        Ok(())
    }
    #[test]
    fn versions() {
        assert!(!super::super::newer("v1.2.0", "1.2.1"));
        assert!(!super::super::newer("v1.1.9", "1.2.0"));
        assert!(super::super::newer("v1.10.0", "1.2.0"));
    }
}
