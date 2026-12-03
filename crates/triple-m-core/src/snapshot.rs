//! Snapshots: copies of the working tree, taken before an agent run and restored on request.
//!
//! A snapshot is stored under `.triple-m/snapshots/<id>/` with a `manifest.json` that
//! records the SHA-256 and size of every file. Restore checks the stored copies against
//! the manifest before it writes anything. Restore never deletes files.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::CoreError;
use crate::registry::is_valid_id;

/// The largest total size of one snapshot, as set in the technical design.
pub const DEFAULT_LIMIT_BYTES: u64 = 1024 * 1024 * 1024;

const STORE: &str = ".triple-m/snapshots";
const MANIFEST: &str = "manifest.json";
const SCHEMA_VERSION: u32 = 1;
/// Never copied, at any depth: git data, build output, snapshots, and the local secrets file.
/// Folders of downloaded or built files that a package manager can recreate are skipped too:
/// copying them would fill the disk and stop the snapshot from being taken at all.
const SKIPPED_DIRS: &[&str] = &[
    ".git",
    "target",
    ".triple-m",
    "node_modules",
    ".venv",
    "venv",
    "__pycache__",
];
/// The most snapshots one project may hold. Each one is a full copy, so an unattended caller
/// cannot fill the disk by taking them forever.
pub const MAX_SNAPSHOTS: usize = 50;
const SKIPPED_FILES: &[&str] = &[".env"];

/// One file in a snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// Path relative to the working tree, with `/` as the separator.
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

/// The record stored next to a snapshot's files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub id: String,
    pub created_unix: u64,
    pub files: Vec<ManifestEntry>,
}

/// What a restore would do, or did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RestorePlan {
    /// Files that differ from the snapshot or are missing. Applying the restore overwrites them.
    pub to_write: Vec<String>,
    /// Files that already match the snapshot.
    pub unchanged: usize,
    /// Files that exist now but are not in the snapshot. Restore leaves them alone.
    pub kept: Vec<String>,
}

/// A new snapshot id from the current time, such as `1733241600-123`.
pub fn new_id() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}-{:03}", now.as_secs(), now.subsec_millis())
}

/// Copies the working tree into a new snapshot. Fails, and leaves nothing behind, if the
/// id is taken or the total size is over `limit_bytes`.
pub fn create(root: &Path, id: &str, limit_bytes: u64) -> Result<Manifest, CoreError> {
    let dir = snapshot_dir(root, id)?;
    if dir.exists() {
        return Err(CoreError::SnapshotExists(id.to_string()));
    }
    if list(root)?.len() >= MAX_SNAPSHOTS {
        return Err(CoreError::SnapshotLimit(MAX_SNAPSHOTS));
    }
    let sources = collect_files(root)?;
    let total: u64 = sources.iter().map(|(_, _, bytes)| *bytes).sum();
    if total > limit_bytes {
        return Err(CoreError::SnapshotTooLarge {
            bytes: total,
            limit: limit_bytes,
        });
    }

    let written = (|| -> Result<Vec<ManifestEntry>, CoreError> {
        let mut files = Vec::with_capacity(sources.len());
        for (rel, source, _) in &sources {
            let target = dir.join(rel);
            let (sha256, bytes) = copy_and_hash(source, &target)?;
            files.push(ManifestEntry {
                path: rel.clone(),
                sha256,
                bytes,
            });
        }
        Ok(files)
    })();

    let files = match written {
        Ok(files) => files,
        Err(err) => {
            let _ = fs::remove_dir_all(&dir);
            return Err(err);
        }
    };
    let manifest = Manifest {
        schema_version: SCHEMA_VERSION,
        id: id.to_string(),
        created_unix: unix_now(),
        files,
    };
    let text = serde_json::to_string_pretty(&manifest)?;
    write_file(&dir.join(MANIFEST), text.as_bytes())?;
    tracing::info!(
        snapshot = id,
        files = manifest.files.len(),
        bytes = total,
        "snapshot written"
    );
    Ok(manifest)
}

/// Snapshot ids in the store, sorted. Empty when no snapshot exists yet.
pub fn list(root: &Path) -> Result<Vec<String>, CoreError> {
    let store = root.join(STORE);
    if !store.is_dir() {
        return Ok(Vec::new());
    }
    let mut ids = Vec::new();
    for entry in read_dir(&store)? {
        let entry = entry.map_err(|e| io_err(&store, e))?;
        if entry.file_type().map_err(|e| io_err(&store, e))?.is_dir() {
            ids.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    ids.sort();
    Ok(ids)
}

/// Works out what restoring snapshot `id` would change. When `apply` is true, it also
/// makes those changes. Every stored copy is checked against the manifest first, so a
/// damaged snapshot is refused before anything is written.
pub fn restore(root: &Path, id: &str, apply: bool) -> Result<RestorePlan, CoreError> {
    let dir = snapshot_dir(root, id)?;
    let manifest = read_manifest(&dir, id)?;

    let mut plan = RestorePlan::default();
    let mut copies = Vec::new();
    for entry in &manifest.files {
        let rel = checked_relative_path(&entry.path)?;
        let stored = dir.join(&rel);
        if !stored.is_file() || hash_file(&stored)? != entry.sha256 {
            return Err(CoreError::SnapshotCorrupt(entry.path.clone()));
        }
        let live = root.join(&rel);
        if live.is_file() && hash_file(&live)? == entry.sha256 {
            plan.unchanged += 1;
        } else {
            plan.to_write.push(entry.path.clone());
            copies.push((stored, live));
        }
    }

    let in_snapshot: BTreeSet<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
    for (rel, _, _) in collect_files(root)? {
        if !in_snapshot.contains(rel.as_str()) {
            plan.kept.push(rel);
        }
    }

    if apply {
        // Check every destination first, so a bad one stops the restore before any file is
        // written. Writing through a symbolic link would change a file outside the project.
        for (_, live) in &copies {
            refuse_links(root, live)?;
        }
        for (stored, live) in &copies {
            if let Some(parent) = live.parent() {
                fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
            }
            fs::copy(stored, live).map_err(|e| io_err(live, e))?;
        }
        tracing::info!(snapshot = id, written = copies.len(), "snapshot restored");
    }
    Ok(plan)
}

/// Fails if `live`, or any folder between `root` and it, is a symbolic link.
fn refuse_links(root: &Path, live: &Path) -> Result<(), CoreError> {
    let rel = live.strip_prefix(root).unwrap_or(live);
    let mut current = root.to_path_buf();
    for part in rel.components() {
        current.push(part);
        if let Ok(meta) = fs::symlink_metadata(&current) {
            if meta.file_type().is_symlink() {
                return Err(CoreError::SnapshotCorrupt(format!(
                    "{} is a symbolic link, so it will not be written through",
                    current.display()
                )));
            }
        }
    }
    Ok(())
}

fn snapshot_dir(root: &Path, id: &str) -> Result<PathBuf, CoreError> {
    if !is_valid_id(id) {
        return Err(CoreError::InvalidSnapshotId(id.to_string()));
    }
    Ok(root.join(STORE).join(id))
}

fn read_manifest(dir: &Path, id: &str) -> Result<Manifest, CoreError> {
    let path = dir.join(MANIFEST);
    if !path.is_file() {
        return Err(CoreError::SnapshotNotFound(id.to_string()));
    }
    let text = fs::read_to_string(&path).map_err(|e| io_err(&path, e))?;
    let manifest: Manifest = serde_json::from_str(&text)?;
    if manifest.schema_version != SCHEMA_VERSION || manifest.id != id {
        return Err(CoreError::SnapshotCorrupt(MANIFEST.to_string()));
    }
    Ok(manifest)
}

/// Turns a manifest path into a safe relative path. Anything that is not a plain name,
/// such as `..`, an absolute path or a drive prefix, is refused.
fn checked_relative_path(path: &str) -> Result<PathBuf, CoreError> {
    let mut out = PathBuf::new();
    for component in Path::new(path).components() {
        match component {
            Component::Normal(part) => {
                // A snapshot never holds these, so a manifest that names one was not made by
                // triple-m. Refusing them stops a planted snapshot from writing git hooks or
                // the secrets file. A colon or a trailing dot or space can name something else
                // on Windows, such as a stream of another file.
                let name = part.to_string_lossy();
                let lower = name.to_ascii_lowercase();
                let trimmed = lower.trim_end_matches(['.', ' ']);
                if SKIPPED_DIRS.contains(&trimmed)
                    || SKIPPED_FILES.contains(&trimmed)
                    || name.contains(':')
                    || trimmed.len() != lower.len()
                {
                    return Err(CoreError::SnapshotCorrupt(path.to_string()));
                }
                out.push(part);
            }
            _ => return Err(CoreError::SnapshotCorrupt(path.to_string())),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(CoreError::SnapshotCorrupt(path.to_string()));
    }
    Ok(out)
}

/// Every copied file in the working tree as (relative path, absolute path, size), sorted by path.
fn collect_files(root: &Path) -> Result<Vec<(String, PathBuf, u64)>, CoreError> {
    let mut out = Vec::new();
    walk(root, root, &mut out)?;
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf, u64)>) -> Result<(), CoreError> {
    for entry in read_dir(dir)? {
        let entry = entry.map_err(|e| io_err(dir, e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        let file_type = entry.file_type().map_err(|e| io_err(&path, e))?;
        if file_type.is_symlink() {
            tracing::warn!(path = %path.display(), "skipping symbolic link");
        } else if file_type.is_dir() {
            if !SKIPPED_DIRS.contains(&name.as_str()) {
                walk(root, &path, out)?;
            }
        } else if file_type.is_file() && !SKIPPED_FILES.contains(&name.as_str()) {
            let bytes = entry.metadata().map_err(|e| io_err(&path, e))?.len();
            out.push((relative(root, &path), path, bytes));
        }
    }
    Ok(())
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Copies `source` to `target` and returns the SHA-256 and byte count of what was copied.
fn copy_and_hash(source: &Path, target: &Path) -> Result<(String, u64), CoreError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|e| io_err(parent, e))?;
    }
    let mut input = File::open(source).map_err(|e| io_err(source, e))?;
    let mut output = File::create(target).map_err(|e| io_err(target, e))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = input.read(&mut buffer).map_err(|e| io_err(source, e))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        output
            .write_all(&buffer[..read])
            .map_err(|e| io_err(target, e))?;
        total += read as u64;
    }
    Ok((to_hex(hasher.finalize().as_slice()), total))
}

fn hash_file(path: &Path) -> Result<String, CoreError> {
    let mut input = File::open(path).map_err(|e| io_err(path, e))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = input.read(&mut buffer).map_err(|e| io_err(path, e))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(to_hex(hasher.finalize().as_slice()))
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    let mut file = File::create(path).map_err(|e| io_err(path, e))?;
    file.write_all(bytes).map_err(|e| io_err(path, e))
}

fn read_dir(dir: &Path) -> Result<fs::ReadDir, CoreError> {
    fs::read_dir(dir).map_err(|e| io_err(dir, e))
}

fn io_err(path: &Path, source: io::Error) -> CoreError {
    CoreError::Io {
        path: path.display().to_string(),
        source,
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// SHA-256 of the five bytes "hello".
    const HELLO_SHA: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(root: &Path, rel: &str) -> String {
        fs::read_to_string(root.join(rel)).unwrap()
    }

    #[test]
    fn create_records_every_file_with_its_hash() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.txt", "hello");
        write(dir.path(), "sub/b.txt", "hello");
        let manifest = create(dir.path(), "snap-1", DEFAULT_LIMIT_BYTES).unwrap();
        assert_eq!(manifest.files.len(), 2);
        assert_eq!(manifest.files[0].path, "a.txt");
        assert_eq!(manifest.files[0].sha256, HELLO_SHA);
        assert_eq!(manifest.files[1].path, "sub/b.txt");
        assert_eq!(manifest.files[1].bytes, 5);
        assert!(dir
            .path()
            .join(".triple-m/snapshots/snap-1/manifest.json")
            .is_file());
    }

    #[test]
    fn create_skips_git_build_output_snapshots_and_env() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "keep.txt", "k");
        write(dir.path(), ".git/HEAD", "ref");
        write(dir.path(), "target/debug/app", "bin");
        write(dir.path(), "nested/target/out", "bin");
        write(dir.path(), ".env", "KEY=1");
        let manifest = create(dir.path(), "snap-2", DEFAULT_LIMIT_BYTES).unwrap();
        let paths: Vec<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["keep.txt"]);
    }

    #[test]
    fn create_refuses_a_tree_over_the_limit_and_leaves_nothing_behind() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "big.txt", "12345");
        let err = create(dir.path(), "too-big", 4).unwrap_err();
        assert!(matches!(
            err,
            CoreError::SnapshotTooLarge { bytes: 5, limit: 4 }
        ));
        assert!(!dir.path().join(".triple-m/snapshots/too-big").exists());
    }

    #[test]
    fn create_refuses_an_existing_id() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.txt", "hello");
        create(dir.path(), "dup", DEFAULT_LIMIT_BYTES).unwrap();
        let err = create(dir.path(), "dup", DEFAULT_LIMIT_BYTES).unwrap_err();
        assert!(matches!(err, CoreError::SnapshotExists(_)));
    }

    #[test]
    fn create_refuses_an_invalid_id() {
        let dir = TempDir::new().unwrap();
        let err = create(dir.path(), "../escape", DEFAULT_LIMIT_BYTES).unwrap_err();
        assert!(matches!(err, CoreError::InvalidSnapshotId(_)));
    }

    #[test]
    fn list_returns_sorted_ids() {
        let dir = TempDir::new().unwrap();
        assert!(list(dir.path()).unwrap().is_empty());
        write(dir.path(), "a.txt", "hello");
        create(dir.path(), "beta", DEFAULT_LIMIT_BYTES).unwrap();
        create(dir.path(), "alpha", DEFAULT_LIMIT_BYTES).unwrap();
        assert_eq!(list(dir.path()).unwrap(), ["alpha", "beta"]);
    }

    #[test]
    fn dry_run_changes_nothing() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.txt", "hello");
        create(dir.path(), "s1", DEFAULT_LIMIT_BYTES).unwrap();
        write(dir.path(), "a.txt", "changed");
        let plan = restore(dir.path(), "s1", false).unwrap();
        assert_eq!(plan.to_write, ["a.txt"]);
        assert_eq!(read(dir.path(), "a.txt"), "changed");
    }

    #[test]
    fn apply_restores_changed_files_and_keeps_new_ones() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.txt", "hello");
        create(dir.path(), "s1", DEFAULT_LIMIT_BYTES).unwrap();
        write(dir.path(), "a.txt", "changed");
        write(dir.path(), "new.txt", "new");
        let plan = restore(dir.path(), "s1", true).unwrap();
        assert_eq!(plan.to_write, ["a.txt"]);
        assert_eq!(plan.kept, ["new.txt"]);
        assert_eq!(read(dir.path(), "a.txt"), "hello");
        assert_eq!(read(dir.path(), "new.txt"), "new");
    }

    #[test]
    fn a_tampered_stored_copy_is_refused_before_anything_is_written() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.txt", "hello");
        write(dir.path(), "b.txt", "other");
        create(dir.path(), "s1", DEFAULT_LIMIT_BYTES).unwrap();
        write(dir.path(), ".triple-m/snapshots/s1/b.txt", "tampered");
        write(dir.path(), "a.txt", "changed");
        let err = restore(dir.path(), "s1", true).unwrap_err();
        assert!(matches!(err, CoreError::SnapshotCorrupt(ref p) if p == "b.txt"));
        assert_eq!(read(dir.path(), "a.txt"), "changed");
    }

    #[test]
    fn a_manifest_path_that_leaves_the_tree_is_refused() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.txt", "hello");
        create(dir.path(), "s1", DEFAULT_LIMIT_BYTES).unwrap();
        let manifest = dir.path().join(".triple-m/snapshots/s1/manifest.json");
        let text = fs::read_to_string(&manifest)
            .unwrap()
            .replace("\"a.txt\"", "\"../escape.txt\"");
        fs::write(&manifest, text).unwrap();
        let err = restore(dir.path(), "s1", true).unwrap_err();
        assert!(matches!(err, CoreError::SnapshotCorrupt(_)));
        assert!(!dir.path().parent().unwrap().join("escape.txt").exists());
    }

    #[test]
    fn restoring_a_missing_snapshot_reports_not_found() {
        let dir = TempDir::new().unwrap();
        let err = restore(dir.path(), "nope", false).unwrap_err();
        assert!(matches!(err, CoreError::SnapshotNotFound(_)));
    }

    /// Makes a snapshot of one file, then renames that file inside the manifest and the store,
    /// as a planted snapshot would.
    fn plant(dir: &TempDir, fake_path: &str) {
        write(dir.path(), "a.txt", "hello");
        create(dir.path(), "snap-x", DEFAULT_LIMIT_BYTES).unwrap();
        let store = dir.path().join(".triple-m/snapshots/snap-x");
        let target = store.join(fake_path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        // Read, then write: copying onto "a.txt:stream" while a.txt is open fails on Windows.
        let bytes = fs::read(store.join("a.txt")).unwrap();
        fs::write(&target, bytes).unwrap();
        let manifest = store.join("manifest.json");
        let text = fs::read_to_string(&manifest)
            .unwrap()
            .replace("a.txt", fake_path);
        fs::write(manifest, text).unwrap();
    }

    #[test]
    fn a_planted_snapshot_cannot_write_git_hooks_or_the_secrets_file() {
        for bad in [
            ".git/hooks/pre-commit",
            ".env",
            "sub/.git/config",
            ".triple-m/x",
            "a.txt:stream",
            "a.txt.",
        ] {
            let dir = TempDir::new().unwrap();
            plant(&dir, bad);
            let err = restore(dir.path(), "snap-x", true).unwrap_err();
            assert!(matches!(err, CoreError::SnapshotCorrupt(_)), "{bad}: {err}");
            assert!(
                !dir.path().join(bad).exists() || bad == "a.txt.",
                "{bad} was written"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn restore_does_not_write_through_a_symbolic_link() {
        let dir = TempDir::new().unwrap();
        let outside = TempDir::new().unwrap();
        write(dir.path(), "a.txt", "hello");
        create(dir.path(), "snap-1", DEFAULT_LIMIT_BYTES).unwrap();
        fs::remove_file(dir.path().join("a.txt")).unwrap();
        let victim = outside.path().join("victim.txt");
        fs::write(&victim, "original").unwrap();
        std::os::unix::fs::symlink(&victim, dir.path().join("a.txt")).unwrap();
        assert!(restore(dir.path(), "snap-1", true).is_err());
        assert_eq!(fs::read_to_string(&victim).unwrap(), "original");

        // A link in a folder on the way counts too.
        let dir2 = TempDir::new().unwrap();
        write(dir2.path(), "sub/b.txt", "hello");
        create(dir2.path(), "snap-2", DEFAULT_LIMIT_BYTES).unwrap();
        fs::remove_dir_all(dir2.path().join("sub")).unwrap();
        std::os::unix::fs::symlink(outside.path(), dir2.path().join("sub")).unwrap();
        assert!(restore(dir2.path(), "snap-2", true).is_err());
        assert!(!outside.path().join("b.txt").exists());
    }

    #[test]
    fn snapshots_skip_downloaded_folders_and_are_capped_in_number() {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "a.txt", "hello");
        write(dir.path(), "node_modules/pkg/index.js", "big");
        let manifest = create(dir.path(), "snap-1", DEFAULT_LIMIT_BYTES).unwrap();
        assert_eq!(manifest.files.len(), 1);
        for i in 2..=MAX_SNAPSHOTS {
            create(dir.path(), &format!("snap-{i}"), DEFAULT_LIMIT_BYTES).unwrap();
        }
        let err = create(dir.path(), "one-too-many", DEFAULT_LIMIT_BYTES).unwrap_err();
        assert!(matches!(err, CoreError::SnapshotLimit(_)));
    }
}
