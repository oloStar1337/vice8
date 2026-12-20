use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::Converter;

/// Identifies one conversion result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CacheKey(blake3::Hash);

impl CacheKey {
    pub fn new(converter: &dyn Converter, input: &[u8]) -> Self {
        Self::parts(converter, &[input])
    }

    fn parts(converter: &dyn Converter, parts: &[&[u8]]) -> Self {
        let mut h = blake3::Hasher::new();
        h.update(converter.id().as_bytes());
        h.update(&[0]);
        h.update(&converter.version().to_le_bytes());
        for part in parts {
            h.update(part);
        }
        CacheKey(h.finalize())
    }

    pub fn to_hex(&self) -> String {
        self.0.to_hex().to_string()
    }
}

/// Content-addressed store under the user's cache directory.
#[derive(Debug, Clone)]
pub struct Cache {
    root: PathBuf,
}

impl Cache {
    /// Opens (creating) a cache at `root`. Refuses locations inside the repo.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        let root = root.into();
        vice8_core::ensure_outside_repo(&root)?;
        std::fs::create_dir_all(&root).with_context(|| format!("creating {}", root.display()))?;
        Ok(Cache { root })
    }

    pub fn path_for(&self, key: &CacheKey) -> PathBuf {
        let hex = key.to_hex();
        self.root.join(&hex[..2]).join(&hex[2..])
    }

    /// Returns the cached output for `input`, converting it first if needed.
    pub fn get_or_convert(&self, converter: &dyn Converter, input: &[u8]) -> Result<PathBuf> {
        let looking = vice8_tracy::zone!("cache: look up");
        let key = CacheKey::new(converter, input);
        let path = self.path_for(&key);
        let found = path.is_file();
        drop(looking);
        if found {
            tracing::trace!(converter = converter.id(), key = %key.to_hex(), "cache: hit");
            return Ok(path);
        }
        self.publish(converter, input, &path)?;
        Ok(path)
    }

    /// Hash the prefix and payload without assembling a temporary buffer on
    /// hits. Read once, and use the converter output directly on cold misses.
    pub fn read_or_convert(
        &self,
        converter: &dyn Converter,
        parts: &[&[u8]],
    ) -> Result<(PathBuf, Vec<u8>)> {
        let path = self.path_for(&CacheKey::parts(converter, parts));
        let read = {
            let _zone = vice8_tracy::zone!("shader cache: read");
            std::fs::read(&path)
        };
        match read {
            Ok(bytes) => Ok((path, bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let bytes = self.publish(converter, &parts.concat(), &path)?;
                Ok((path, bytes))
            }
            Err(e) => {
                // A temporarily locked file must not cause a missing shader
                // or an attempt to delete another worker's output.
                tracing::debug!(error = %e, "cache read failed, converting in memory");
                Ok((path, converter.convert(&parts.concat())?))
            }
        }
    }

    fn publish(&self, converter: &dyn Converter, input: &[u8], path: &Path) -> Result<Vec<u8>> {
        let output = converter
            .convert(input)
            .with_context(|| format!("converter {} v{}", converter.id(), converter.version()))?;
        let _zone = vice8_tracy::zone!("cache: write");
        let dir = path.parent().expect("hashed path has a parent");
        std::fs::create_dir_all(dir)?;
        // Write-then-rename so readers never see partial output.
        let tmp = tempfile_in(dir);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        let written = file.write_all(&output);
        drop(file);
        let published = written.and_then(|()| std::fs::rename(&tmp, path));
        if published.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        published?;
        Ok(output)
    }
}

fn tempfile_in(dir: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    dir.join(format!(".tmp-{}-{n}", std::process::id()))
}

#[cfg(test)]
#[test]
fn segmented_read_publishes_once_and_uses_legacy_keys() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Copy(AtomicUsize);
    impl Converter for Copy {
        fn id(&self) -> &'static str {
            "segmented"
        }
        fn version(&self) -> u32 {
            2
        }
        fn convert(&self, input: &[u8]) -> Result<Vec<u8>> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(input.to_vec())
        }
    }
    let conv = Copy(AtomicUsize::new(0));
    let dir = tempfile_in(&std::env::temp_dir());
    std::fs::create_dir(&dir).unwrap();
    let cache = Cache { root: dir.clone() };
    let bytes = vec![71u8; 16387];
    let expected = cache.path_for(&CacheKey::new(&conv, &bytes));
    for n in [0, 1, 67, 1024, 1025, bytes.len()] {
        let (path, out) = cache
            .read_or_convert(&conv, &[&bytes[..n], &[], &bytes[n..]])
            .unwrap();
        assert_eq!(path, expected);
        assert_eq!(out, bytes);
    }
    assert_eq!(conv.0.load(Ordering::Relaxed), 1);
    assert_eq!(std::fs::read(&expected).unwrap(), bytes);
    std::fs::remove_file(&expected).unwrap();
    std::fs::remove_dir(expected.parent().unwrap()).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
