//! State files under `.cache/`: read when present, replaced atomically (a
//! temporary file in the same directory, written, synced, renamed over the
//! old one), so an interrupted run never leaves half a cache behind.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("could not read {path}")]
    Read { path: PathBuf, source: io::Error },
    #[error("{path} is not what this tool wrote")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("could not write {path}")]
    Write { path: PathBuf, source: io::Error },
    #[error("could not encode {path}")]
    Encode {
        path: PathBuf,
        source: serde_json::Error,
    },
}

/// The file's contents, or the default when there is no file yet.
pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> Result<T, StoreError> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|source| StoreError::Parse {
            path: path.to_owned(),
            source,
        }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(source) => Err(StoreError::Read {
            path: path.to_owned(),
            source,
        }),
    }
}

pub fn save_json<T: Serialize>(path: &Path, value: &T) -> Result<(), StoreError> {
    let bytes = serde_json::to_vec(value).map_err(|source| StoreError::Encode {
        path: path.to_owned(),
        source,
    })?;
    write_atomic(path, &bytes)
}

/// Replaces `path` with `bytes` all at once, creating its directory.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let err = |source| StoreError::Write {
        path: path.to_owned(),
        source,
    };
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(err)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(err)?;
    tmp.write_all(bytes).map_err(err)?;
    tmp.as_file().sync_all().map_err(err)?;
    tmp.persist(path).map_err(|e| err(e.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_defaults() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("nested").join("state.json");
        let empty: Vec<u32> = load_json(&path).expect("a missing file is the default");
        assert!(empty.is_empty());
        save_json(&path, &vec![1u32, 2, 3]).expect("writes");
        save_json(&path, &vec![4u32]).expect("replaces");
        let back: Vec<u32> = load_json(&path).expect("reads");
        assert_eq!(back, vec![4]);
        assert_eq!(
            fs::read_dir(path.parent().expect("has a parent"))
                .expect("lists")
                .count(),
            1,
            "no temporary files left"
        );
    }
}
