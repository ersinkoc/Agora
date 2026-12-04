//! Owner-approved local object stores for otherwise plain checkouts.

use std::{
    fs, io,
    path::{Component, Path, PathBuf, Prefix},
    sync::OnceLock,
};

use agora_platform::{canonicalize_plain, directory_identity};
use serde::{Deserialize, Serialize};

use super::{entries_free, links_free, no_commondir, Alternates, LINK_FILE_MAX};

const REGISTRY: &str = "trusted-alternates";
const RECORD_MAX: u64 = 64 * 1024;
static DATA: OnceLock<PathBuf> = OnceLock::new();

#[cfg(test)]
thread_local! {
    static TEST_DATA: std::cell::OnceCell<PathBuf> = const { std::cell::OnceCell::new() };
}

#[cfg(test)]
pub(super) fn set_test_data(data: &Path) {
    TEST_DATA.with(|slot| assert!(slot.set(data.to_path_buf()).is_ok()));
}

/// Select the node's registry once in a process which operates on the node's Git data.
pub fn configure(data: &Path) -> bool {
    let path = canonicalize_plain(data).unwrap_or_else(|_| data.to_path_buf());
    DATA.get_or_init(|| path.clone()) == &path
}

fn lock_writers(data: &Path) -> io::Result<fs::File> {
    let file = agora_platform::open_lock_private(&data.join("alternates.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(fs::TryLockError::WouldBlock) => Err(io::Error::from(io::ErrorKind::WouldBlock)),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Store {
    path: PathBuf,
    identity: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Baseline {
    checkout: PathBuf,
    git_identity: String,
    alternates: String,
    stores: Vec<Store>,
}

fn invalid() -> io::Error {
    io::Error::from(io::ErrorKind::InvalidData)
}

fn absent(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

fn folder(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
}

fn store(path: &Path) -> io::Result<Store> {
    if !path.is_absolute()
        || matches!(
            path.components().next(),
            Some(Component::Prefix(prefix))
                if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        )
        || path.file_name().is_none_or(|name| name != "objects")
    {
        return Err(invalid());
    }
    let canonical = canonicalize_plain(path)?;
    if path != canonical || !folder(path) {
        return Err(invalid());
    }
    let info = path.join("info");
    if !(folder(&info) || absent(&info))
        || !absent(&info.join("alternates"))
        || !absent(&info.join("http-alternates"))
        || !entries_free(path)
        || !entries_free(&path.join("pack"))
    {
        return Err(invalid());
    }
    Ok(Store {
        identity: directory_identity(path)?.record_key(),
        path: canonical,
    })
}

impl Baseline {
    /// Capture the exact settings and validate the shape of the checkout and its direct stores without running Git.
    pub fn capture(checkout: &Path) -> io::Result<Self> {
        let checkout = canonicalize_plain(checkout)?;
        let git_dir = checkout.join(".git");
        let git_identity = directory_identity(&git_dir)?.record_key();
        if !no_commondir(&git_dir) || !links_free(&git_dir) {
            return Err(invalid());
        }
        let Alternates::Recorded {
            local: Some(bytes),
            http: None,
        } = Alternates::read(&git_dir)
        else {
            return Err(invalid());
        };
        let alternates = String::from_utf8(bytes).map_err(|_| invalid())?;
        let stores = alternates
            .split_terminator('\n')
            .map(|line| {
                // Git can parse quoting and ignore comments. The first rung accepts only
                // the literal absolute path lines Git writes for a direct reference clone.
                if line.is_empty()
                    || line.starts_with('#')
                    || line.contains('"')
                    || line.chars().any(char::is_control)
                {
                    return Err(invalid());
                }
                store(Path::new(line))
            })
            .collect::<io::Result<Vec<_>>>()?;
        if stores.is_empty()
            || stores
                .iter()
                .any(|target| target.path.starts_with(&git_dir))
        {
            return Err(invalid());
        }
        Ok(Self {
            checkout,
            git_identity,
            alternates,
            stores,
        })
    }

    pub(super) fn fingerprint(&self) -> Option<String> {
        let bytes = serde_json::to_vec(self).ok()?;
        let digest = ring::digest::digest(&ring::digest::SHA256, &bytes);
        Some(digest.as_ref().iter().map(|b| format!("{b:02x}")).collect())
    }

    pub fn checkout(&self) -> &Path {
        &self.checkout
    }

    pub fn stores(&self) -> impl Iterator<Item = &Path> {
        self.stores.iter().map(|store| store.path.as_path())
    }

    /// Compare a known agent folder and its Git common folder against the
    /// registered checkout and object stores.
    pub fn overlaps_agent(&self, path: &Path) -> bool {
        if !path.is_absolute() {
            return true;
        }
        let folder = canonicalize_plain(path).unwrap_or_else(|_| path.to_path_buf());
        let overlap = |candidate: &Path| {
            let related = |protected: &Path| {
                candidate.starts_with(protected) || protected.starts_with(candidate)
            };
            related(&self.checkout) || self.stores().any(related)
        };
        if overlap(&folder) {
            return true;
        }
        for ancestor in folder.ancestors() {
            let dotgit = ancestor.join(".git");
            match fs::symlink_metadata(&dotgit) {
                Ok(metadata) if metadata.is_file() => {
                    let common = crate::sandbox::git_dirs(ancestor)
                        .map(|(_, common)| common)
                        .or_else(|| super::gitfile_target(&dotgit));
                    return common
                        .and_then(|path| canonicalize_plain(&path).ok())
                        .is_none_or(|path| overlap(&path));
                }
                Ok(metadata) if metadata.is_dir() => return overlap(&dotgit),
                Ok(_) => return true,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return true,
            }
        }
        false
    }

    /// Recheck the inspected value before recording it. The caller checks whether
    /// the checkout or store is in use before calling this.
    pub fn save(&self, data: &Path) -> io::Result<()> {
        if Self::capture(&self.checkout)? != *self {
            return Err(invalid());
        }
        agora_platform::ensure_private_dir(&data.join(REGISTRY))?;
        let contents = serde_json::to_vec(self).map_err(io::Error::other)?;
        if contents.len() as u64 > RECORD_MAX {
            return Err(invalid());
        }
        let _writer = lock_writers(data)?;
        let path = record_path(data, &self.checkout);
        agora_platform::write_private(&path, &contents)?;
        if !Self::capture(&self.checkout).is_ok_and(|current| current == *self) {
            remove_record(&path)?;
            return Err(invalid());
        }
        Ok(())
    }
}

fn record_path(data: &Path, checkout: &Path) -> PathBuf {
    let d = ring::digest::digest(
        &ring::digest::SHA256,
        checkout.as_os_str().as_encoded_bytes(),
    );
    let name: String = d.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    data.join(REGISTRY).join(format!("{name}.json"))
}

fn read_record(path: &Path) -> io::Result<Baseline> {
    let bytes = agora_platform::read_small_regular_file_no_follow(path, RECORD_MAX)?;
    let record: Baseline = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
    if record.alternates.len() as u64 > LINK_FILE_MAX {
        return Err(invalid());
    }
    Ok(record)
}

/// The node's data folder, once [`configure`]d: where `super::gitlinks` puts its private copy of an index for git to list (F2410).
pub(super) fn data_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(data) = TEST_DATA.with(|slot| slot.get().cloned()) {
        return Some(data);
    }
    DATA.get().cloned()
}

/// A missing record keeps the old plain-checkout policy. An unreadable or stale
/// record refuses the pin even if the alternates file has since been deleted.
pub(super) fn verified(checkout: &Path) -> io::Result<Option<Baseline>> {
    #[cfg(test)]
    if let Some(data) = TEST_DATA.with(|slot| slot.get().cloned()) {
        return verified_in(&data, checkout);
    }
    DATA.get()
        .map_or(Ok(None), |data| verified_in(data, checkout))
}

fn verified_in(data: &Path, checkout: &Path) -> io::Result<Option<Baseline>> {
    match read_record(&record_path(data, checkout)) {
        Ok(record) if record.checkout == checkout && Baseline::capture(checkout)? == record => {
            Ok(Some(record))
        }
        Ok(_) => Err(invalid()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Remove any baseline for the given checkout.
pub fn revoke(data: &Path, checkout: &Path) -> io::Result<()> {
    let checkout = canonicalize_plain(checkout)?;
    if absent(&data.join(REGISTRY)) {
        return Ok(());
    }
    let _writer = lock_writers(data)?;
    remove_record(&record_path(data, &checkout))
}

fn remove_record(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Recorded checkouts for the local doctor command.
pub fn checkouts(data: &Path) -> io::Result<Vec<PathBuf>> {
    let paths = match fs::read_dir(data.join(REGISTRY)) {
        Ok(paths) => paths,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut checkouts = Vec::new();
    for entry in paths {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let record = read_record(&path)?;
            if record_path(data, &record.checkout) != path {
                return Err(invalid());
            }
            checkouts.push(record.checkout);
        }
    }
    checkouts.sort();
    Ok(checkouts)
}
