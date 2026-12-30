//! pi-square 的本地状态标记只用于防止误接管，不是签名或管理员授权。
use crate::{DirectoryOpenDisposition, open_directory_no_reparse, validate_local_directory_path};
use anyhow::{Result, ensure};
use std::fs;
use std::io::Write;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::OwnedHandle;
use std::path::{Component, Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TRAVERSE,
};

const OWNER: &[u8] = b"pi-square/windows-sandbox/v1\n";
const DEFAULT_FOLDER: &str = "pi-square-sandbox-state";

pub fn root(explicit: Option<PathBuf>, local: Option<PathBuf>) -> Result<PathBuf> {
    let path = match explicit {
        Some(path) => path,
        None => local
            .ok_or_else(|| anyhow::anyhow!("missing LOCALAPPDATA"))?
            .join(DEFAULT_FOLDER),
    };
    validate_root(&path)?;
    Ok(path)
}

pub fn validate_root(path: &Path) -> Result<()> {
    validate_local_directory_path(path)?;
    // sandbox-state 是受管 Desktop 的显式目录名，不继承旧产品的 Home。
    ensure!(
        matches!(
            path.file_name().and_then(|n| n.to_str()),
            Some(DEFAULT_FOLDER | "sandbox-state")
        ),
        "unexpected sandbox state directory"
    );
    for component in path.components() {
        if let Component::Normal(name) = component {
            let name = name.to_string_lossy().to_ascii_lowercase();
            let stem = name
                .trim_start_matches('.')
                .split(['.', '_', '-', ' '])
                .next()
                .unwrap_or("");
            ensure!(
                !name.ends_with(['.', ' '])
                    && !name.contains('~')
                    && !matches!(stem, "tengen" | "tengen2" | "tengendata" | "codex"),
                "foreign or aliased sandbox state directory"
            );
        }
    }
    Ok(())
}

pub fn open(path: &Path, initialize: bool) -> Result<OwnedHandle> {
    validate_root(path)?;
    let handle = open_directory_no_reparse(
        path,
        FILE_TRAVERSE,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        if initialize {
            DirectoryOpenDisposition::OpenOrCreate
        } else {
            DirectoryOpenDisposition::OpenExisting
        },
    )?;
    let marker = path.join(".pi-square-owner");
    if initialize && fs::read_dir(path)?.next().is_none() {
        let mut file = fs::File::create_new(&marker)?;
        file.write_all(OWNER)?;
        file.sync_all()?;
    }
    let meta = fs::symlink_metadata(&marker)?;
    ensure!(
        meta.is_file()
            && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
            && meta.len() == OWNER.len() as u64
            && fs::read(marker)? == OWNER,
        "invalid sandbox owner"
    );
    for name in [".sandbox", ".sandbox-bin", ".sandbox-secrets", "cap_sid"] {
        match fs::symlink_metadata(path.join(name)) {
            Ok(entry) => ensure!(
                entry.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
                "redirected sandbox state"
            ),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
    }
    Ok(handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_empty_product_root_may_initialize() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = root(None, Some(tmp.path().to_path_buf()))?;
        assert!(open(&path, false).is_err());
        let host = open(&path, true)?;
        let setup = open(&path, false)?;
        drop((host, setup));
        fs::write(path.join(".pi-square-owner"), b"other")?;
        assert!(open(&path, true).is_err());
        let unmarked = tmp.path().join("sandbox-state");
        fs::create_dir(&unmarked)?;
        fs::write(unmarked.join("cap_sid"), b"unrelated")?;
        assert!(open(&unmarked, true).is_err());
        assert!(!unmarked.join(".pi-square-owner").exists());
        Ok(())
    }

    #[test]
    fn rejects_legacy_and_ambiguous_paths_before_io() {
        assert!(root(None, None).is_err());
        for path in [
            r"C:\.tengen\sandbox-state",
            r"C:\Tengen2\sandbox-state",
            r"D:\.codex\sandbox-state",
            r"C:\users\TENGEN~1\sandbox-state",
            r"C:\home",
            r"..\sandbox-state",
            r"\\server\share\sandbox-state",
        ] {
            assert!(validate_root(Path::new(path)).is_err(), "{path}");
        }
    }
}
