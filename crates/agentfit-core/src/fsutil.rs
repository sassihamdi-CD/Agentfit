//! Filesystem helpers with explicit resource bounds.
//!
//! AgentFit reads user-owned configuration files. These helpers centralize the
//! small set of safety checks shared by discovery, repair planning and repair
//! application so an oversized or non-regular path can never cause unbounded
//! memory use or an unexpected read.

use std::io;
use std::path::Path;

/// Maximum size of an OpenCode configuration file AgentFit will read.
///
/// Real `opencode.json(c)` files are measured in kilobytes. 16 MiB is a
/// deliberately generous ceiling that still bounds memory use for accidental
/// (a dumped log renamed to `.json`) or malicious inputs.
pub const MAX_CONFIG_BYTES: u64 = 16 * 1024 * 1024;

/// Read a UTF-8 text file, refusing non-regular files and files larger than
/// `max_bytes`.
///
/// The size and type are taken from [`std::fs::metadata`] (which follows
/// symlinks) before any bytes are read, so an oversized file is never fully
/// loaded into memory.
pub fn read_to_string_bounded(path: &Path, max_bytes: u64) -> io::Result<String> {
    let metadata = std::fs::metadata(path)
        .map_err(|e| io::Error::new(e.kind(), format!("cannot stat {}: {e}", path.display())))?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a regular file", path.display()),
        ));
    }
    if metadata.len() > max_bytes {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{} is {} bytes, over the {} byte read limit",
                path.display(),
                metadata.len(),
                max_bytes
            ),
        ));
    }
    std::fs::read_to_string(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_normal_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ok.json");
        std::fs::write(&file, "{}").unwrap();
        assert_eq!(read_to_string_bounded(&file, 1024).unwrap(), "{}");
    }

    #[test]
    fn rejects_oversized_file_before_reading() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("big.json");
        std::fs::write(&file, vec![b'x'; 64]).unwrap();
        let err = read_to_string_bounded(&file, 16).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("read limit"));
    }

    #[test]
    fn rejects_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let err = read_to_string_bounded(&dir.path().join("missing"), 1024).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn rejects_directory() {
        let dir = tempfile::tempdir().unwrap();
        let err = read_to_string_bounded(dir.path(), 1024).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }

    #[cfg(unix)]
    #[test]
    fn follows_symlink_to_regular_file() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.json");
        let link = dir.path().join("link.json");
        std::fs::write(&real, "{\"a\":1}").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert_eq!(read_to_string_bounded(&link, 1024).unwrap(), "{\"a\":1}");
    }
}
