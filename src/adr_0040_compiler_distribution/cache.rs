use crate::adr_0038_cache_lifetime::Digest;
use rustix::fs::{Access, access};
use sha2::{Digest as _, Sha256};
use std::{
    env, fs,
    hash::Hash,
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
};

// Bound memory even for a sparse or corrupt cache file.
const MAX_ENTRY: u64 = 64 * 1024 * 1024;
const XCODE: &str = "/Applications/Xcode.app/Contents";
const BIN: &str = "Developer/Toolchains/XcodeDefault.xctoolchain/usr/bin";
const SDK: &str = "Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk";

pub(super) struct Entry {
    path: PathBuf,
    uid: u32,
    key: [u8; 32],
}

fn installed_xcode(clang: &Path, sdk: &Path) -> bool {
    let root = Path::new(XCODE);
    let Some(path) = env::var_os("PATH") else {
        return false;
    };
    let xcrun = env::split_paths(&path)
        .map(|p| p.join("xcrun"))
        .find(|p| p.is_file());
    cfg!(all(target_os = "macos", target_arch = "aarch64"))
        && xcrun.as_deref() == Some(Path::new("/usr/bin/xcrun"))
        && clang == root.join(BIN).join("clang")
        && access(clang, Access::EXEC_OK).is_ok()
        && access(root.join(BIN).join("ld"), Access::EXEC_OK).is_ok()
        && sdk.canonicalize().is_ok_and(|path| path == root.join(SDK))
        && env::var_os("SDKROOT").is_none_or(|s| s == root.join(SDK) || s == sdk)
        && env::var_os("DEVELOPER_DIR").is_none_or(|s| s == root.join("Developer"))
        && !env::vars_os().any(|(name, _)| {
            let name = name.to_string_lossy();
            matches!(
                name.as_ref(),
                "CPATH"
                    | "C_INCLUDE_PATH"
                    | "CPLUS_INCLUDE_PATH"
                    | "COMPILER_PATH"
                    | "LIBRARY_PATH"
                    | "TOOLCHAINS"
                    | "SOURCE_DATE_EPOCH"
                    | "GCC_EXEC_PREFIX"
            ) || name.ends_with("_DEPLOYMENT_TARGET")
                || (name.starts_with("CC_")
                    && !matches!(
                        name.as_ref(),
                        "CC_PRINT_PROC_STAT" | "CC_PRINT_PROC_STAT_FILE"
                    ))
                || ["CCC_", "DYLD_", "LD_", "RC_", "XCRUN_"]
                    .iter()
                    .any(|p| name.starts_with(p))
        })
}

// Use the installed Xcode release as a unit. Its resource seal identifies
// the bundled headers, libraries and tools. Also hash both drivers directly.
fn identity(link: &Command, source: &Path, output: &Path, c: &str) -> Option<blake3::Hash> {
    let root = Path::new(XCODE);
    let mut hash = Digest::default();
    (
        "native-v1",
        env!("ALUNAN_CHECKER"),
        crate::adr_0069_compilation_targets::current().name,
        source.canonicalize().ok()?,
        output.file_name()?,
        link.get_program(),
        link.get_args().collect::<Vec<_>>(),
        c,
    )
        .hash(&mut hash);
    for path in [
        root.join("version.plist"),
        root.join("_CodeSignature/CodeResources"),
        root.join(BIN).join("clang"),
        root.join(BIN).join("ld"),
        root.join(SDK).join("SDKSettings.json"),
        PathBuf::from("/System/Library/CoreServices/SystemVersion.plist"),
    ] {
        let info = path.symlink_metadata().ok()?;
        if !info.is_file()
            || info.uid() != 0
            || info.mode() & 0o022 != 0
            || path.canonicalize().ok()? != path
        {
            return None;
        }
        let mut file = fs::File::open(path).ok()?;
        let mut digest = Sha256::new();
        let mut buffer = [0; 64 * 1024];
        loop {
            let count = file.read(&mut buffer).ok()?;
            if count == 0 {
                break;
            }
            digest.update(&buffer[..count]);
        }
        hash.0.update(&digest.finalize());
    }
    Some(hash.0.finalize())
}

fn directory(home: &Path, uid: u32) -> Option<PathBuf> {
    if !home.is_absolute() {
        return None;
    }
    let mut dir = home.to_owned();
    for part in ["", "Library", "Caches", "alunan", "native-v1"] {
        if !part.is_empty() {
            dir.push(part);
            if !dir.try_exists().ok()? {
                fs::DirBuilder::new().mode(0o700).create(&dir).ok()?;
            }
        }
        let info = dir.symlink_metadata().ok()?;
        let forbidden = if part == "native-v1" { 0o077 } else { 0o022 };
        if !info.is_dir() || info.uid() != uid || info.mode() & forbidden != 0 {
            return None;
        }
    }
    Some(dir)
}

fn private_file(path: &Path, uid: u32) -> Option<fs::File> {
    let info = path.symlink_metadata().ok()?;
    if !info.is_file() || info.uid() != uid || info.mode() & 0o077 != 0 || info.nlink() != 1 {
        return None;
    }
    fs::File::open(path).ok()
}

// Keep the authentication key separate from the disposable executable entries.
fn secret(dir: &Path, uid: u32) -> Option<[u8; 32]> {
    let path = dir.join("native-key-v1");
    let mut bytes = [0; 32];
    if !path.try_exists().ok()? {
        fs::File::open("/dev/urandom")
            .ok()?
            .read_exact(&mut bytes)
            .ok()?;
        let mut temp = tempfile::NamedTempFile::new_in(dir).ok()?;
        temp.write_all(&bytes).ok()?;
        if temp.persist_noclobber(&path).is_ok() {
            return Some(bytes);
        }
    }
    let mut file = private_file(&path, uid)?;
    if file.metadata().ok()?.len() != 32 {
        return None;
    }
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

impl Entry {
    pub(super) fn for_build(
        link: &mut Command,
        sdk: &Path,
        source: &Path,
        output: &Path,
        c: &str,
    ) -> Option<Self> {
        if !installed_xcode(Path::new(link.get_program()), sdk) {
            return None;
        }
        link.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .arg("--no-default-config");
        for name in ["CC_PRINT_PROC_STAT", "CC_PRINT_PROC_STAT_FILE"] {
            if let Some(value) = env::var_os(name) {
                link.env(name, value);
            }
        }
        // The caller created a fresh staging directory as the effective user.
        let uid = output.parent()?.metadata().ok()?.uid();
        let dir = directory(&env::home_dir()?, uid)?;
        let secret = secret(dir.parent()?, uid)?;
        let id = identity(link, source, output, c)?;
        Some(Self {
            path: dir.join(id.to_hex().as_str()),
            uid,
            key: blake3::keyed_hash(&secret, id.as_bytes()).into(),
        })
    }

    pub(super) fn restore(&self, output: &Path) -> Option<String> {
        let mut file = private_file(&self.path, self.uid)?;
        let mut tag = [0; 32];
        file.read_exact(&mut tag).ok()?;
        let mut data = Vec::new();
        let size = file.metadata().ok()?.len();
        if size > MAX_ENTRY {
            return None;
        }
        file.take(size).read_to_end(&mut data).ok()?;
        if blake3::keyed_hash(&self.key, &data) != tag {
            return None;
        }
        let end = data.iter().position(|b| *b == 0)?;
        let version = std::str::from_utf8(&data[..end]).ok()?;
        let mut exe = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o777)
            .open(output)
            .ok()?;
        exe.write_all(&data[end + 1..]).ok()?;
        Some(version.to_owned())
    }

    pub(super) fn publish(&self, output: &Path, version: &str) -> io::Result<()> {
        let mut data = version.as_bytes().to_vec();
        data.push(0);
        let mut exe = fs::File::open(output)?;
        if exe.metadata()?.len() + data.len() as u64 + 32 > MAX_ENTRY {
            return Ok(());
        }
        exe.read_to_end(&mut data)?;
        let mut temp = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
        temp.write_all(blake3::keyed_hash(&self.key, &data).as_bytes())?;
        temp.write_all(&data)?;
        temp.persist(&self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn only_a_complete_entry_for_this_build_can_restore_the_executable() {
        let home = tempfile::tempdir().unwrap();
        let uid = home.path().metadata().unwrap().uid();
        let dir = directory(home.path(), uid).unwrap();
        let key = secret(dir.parent().unwrap(), uid).unwrap();
        let mut entry = Entry {
            path: dir.join("entry"),
            uid,
            key,
        };
        let exe = home.path().join("program");
        fs::write(&exe, b"verified").unwrap();
        entry.publish(&exe, "clang").unwrap();
        fs::remove_file(&exe).unwrap();
        assert_eq!(entry.restore(&exe).as_deref(), Some("clang"));
        assert_eq!(fs::read(&exe).unwrap(), b"verified");
        assert_ne!(exe.metadata().unwrap().mode() & 0o100, 0);
        fs::remove_file(&exe).unwrap();

        entry.key = [0; 32];
        assert!(entry.restore(&exe).is_none());
        let mut bytes = fs::read(&entry.path).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        fs::write(&entry.path, &bytes).unwrap();
        entry.key = key;
        assert!(entry.restore(&exe).is_none());
        fs::write(&entry.path, &bytes[..12]).unwrap();
        assert!(entry.restore(&exe).is_none());
        assert!(!exe.exists());
    }

    #[test]
    fn cache_directories_must_be_private_and_cannot_redirect_into_a_checkout() {
        let home = tempfile::tempdir().unwrap();
        let uid = home.path().metadata().unwrap().uid();
        let dir = directory(home.path(), uid).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(directory(home.path(), uid).is_none());
        let checkout = home.path().join("checkout");
        fs::rename(&dir, &checkout).unwrap();
        fs::set_permissions(&checkout, fs::Permissions::from_mode(0o700)).unwrap();
        symlink(checkout, dir).unwrap();
        assert!(directory(home.path(), uid).is_none());
    }
}
