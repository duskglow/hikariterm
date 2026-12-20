//! SFTP: browsing remote folders and copying files both ways, with
//! progress, cancellation and a policy for names that already exist.
//!
//! Remote paths are POSIX strings ("/home/me/file.txt"); local paths are
//! native [`Path`]s.

use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use rand::RngExt;
use russh_sftp::client::error::Error as SftpClientError;
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::FileType;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use crate::{SshConnection, SshError};

const CHUNK: usize = 256 * 1024;
const MAX_WALK_DEPTH: usize = 64;
const MAX_WALK_ITEMS: usize = 100_000;

pub use russh_sftp::client::SftpSession as Sftp;

/// Opens an SFTP session on an existing connection.
pub async fn open(conn: &SshConnection) -> Result<SftpSession, SshError> {
    let channel = conn.handle.channel_open_session().await?;
    channel.request_subsystem(true, "sftp").await?;
    SftpSession::new(channel.into_stream())
        .await
        .map_err(|e| SshError::Protocol(format!("the server did not start SFTP: {e}")))
}

/// Maps SFTP errors: server status errors (e.g. not found, permission denied)
/// become `SftpStatus` so the live SFTP channel is kept; transport/EOF errors
/// become `Protocol` so the caller can reopen the session.
fn sftp_err(e: SftpClientError) -> SshError {
    match e {
        SftpClientError::Status(_) => SshError::SftpStatus(e.to_string()),
        other => SshError::Protocol(other.to_string()),
    }
}

/// Validates a single directory entry filename received from an SFTP server or
/// caller so it can never escape a target local directory on Unix or Windows.
pub fn validate_entry_name(name: &str) -> Result<(), SshError> {
    if name.is_empty() || name == "." || name == ".." {
        return Err(SshError::Protocol(format!(
            "unsafe file name from server: {name:?}"
        )));
    }
    if name.contains(['/', '\\', '\0', ':'])
        || name.chars().any(|c| c.is_control())
        || name.ends_with([' ', '.'])
    {
        return Err(SshError::Protocol(format!(
            "unsafe file name from server: {name:?}"
        )));
    }
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    ) {
        return Err(SshError::Protocol(format!(
            "reserved device name from server: {name:?}"
        )));
    }
    let mut comps = Path::new(name).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(()),
        _ => Err(SshError::Protocol(format!(
            "unsafe file name from server: {name:?}"
        ))),
    }
}

fn ensure_within_dir(canonical_root: &Path, candidate_dir: &Path) -> Result<(), SshError> {
    let resolved = std::fs::canonicalize(candidate_dir)?;
    if !resolved.starts_with(canonical_root) {
        return Err(SshError::Protocol(
            "download path escapes destination directory".into(),
        ));
    }
    Ok(())
}

fn random_hex() -> String {
    let mut bytes = [0u8; 8];
    rand::rng().fill(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ------------------------------------------------------------------ browse

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
    Other,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteEntry {
    pub name: String,
    pub path: String,
    pub kind: EntryKind,
    pub size: u64,
    /// Unix seconds.
    pub modified: Option<u64>,
    /// "rwxr-xr-x" style, when the server reports permissions.
    pub permissions: Option<String>,
}

fn kind_of(t: FileType) -> EntryKind {
    match t {
        FileType::File => EntryKind::File,
        FileType::Dir => EntryKind::Dir,
        FileType::Symlink => EntryKind::Symlink,
        FileType::Other => EntryKind::Other,
    }
}

fn mode_string(mode: u32) -> String {
    let bits = [
        (0o400, 'r'),
        (0o200, 'w'),
        (0o100, 'x'),
        (0o040, 'r'),
        (0o020, 'w'),
        (0o010, 'x'),
        (0o004, 'r'),
        (0o002, 'w'),
        (0o001, 'x'),
    ];
    bits.iter()
        .map(|&(b, c)| if mode & b != 0 { c } else { '-' })
        .collect()
}

/// Joins a remote directory and a name with exactly one '/'.
pub fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() || dir == "." {
        name.to_string()
    } else if dir.ends_with('/') {
        format!("{dir}{name}")
    } else {
        format!("{dir}/{name}")
    }
}

/// The parent of a remote path ("/a/b" -> "/a", "/a" -> "/").
pub fn parent(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rfind('/') {
        Some(0) => "/".into(),
        Some(i) => trimmed[..i].into(),
        None => ".".into(),
    }
}

/// The user's home directory on the server.
pub async fn home(sftp: &SftpSession) -> Result<String, SshError> {
    sftp.canonicalize(".").await.map_err(sftp_err)
}

/// Lists a remote folder: folders first, then by name.
pub async fn list(sftp: &SftpSession, dir: &str) -> Result<Vec<RemoteEntry>, SshError> {
    let mut out: Vec<RemoteEntry> = sftp
        .read_dir(dir)
        .await
        .map_err(sftp_err)?
        .filter(|e| e.file_name() != "." && e.file_name() != "..")
        .filter_map(|e| {
            let name = e.file_name();
            if validate_entry_name(&name).is_err() {
                return None;
            }
            let meta = e.metadata();
            Some(RemoteEntry {
                path: join(dir, &name),
                name,
                kind: kind_of(e.file_type()),
                size: meta.size.unwrap_or(0),
                modified: meta.mtime.map(u64::from),
                permissions: meta.permissions.map(mode_string),
            })
        })
        .collect();
    out.sort_by(|a, b| {
        (b.kind == EntryKind::Dir)
            .cmp(&(a.kind == EntryKind::Dir))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

/// Deletes a file, or a folder and everything in it.
pub async fn remove_recursive(sftp: &SftpSession, path: &str) -> Result<(), SshError> {
    let meta = sftp.symlink_metadata(path).await.map_err(sftp_err)?;
    if meta.file_type() == FileType::Dir {
        for entry in list(sftp, path).await? {
            Box::pin(remove_recursive(sftp, &entry.path)).await?;
        }
        sftp.remove_dir(path).await.map_err(sftp_err)
    } else {
        sftp.remove_file(path).await.map_err(sftp_err)
    }
}

// --------------------------------------------------------------- transfers

/// What to do when the destination already has an item with the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Conflict {
    Overwrite,
    /// Keep both: the new copy gets a name like "report (1).txt".
    Rename,
    Skip,
}

/// Running totals, reported as a transfer goes.
#[derive(Debug, Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub bytes: u64,
    pub total: u64,
    pub files_done: u32,
    pub files_total: u32,
    pub skipped: u32,
}

/// "name.ext" -> "name (n).ext"; dotfiles and extensionless names get the suffix at the end.
pub fn numbered(name: &str, n: u32) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => format!("{} ({n}){}", &name[..i], &name[i..]),
        _ => format!("{name} ({n})"),
    }
}

/// One file to copy, discovered by walking the source.
struct Item {
    /// Path relative to the transfer root, '/'-separated.
    rel: String,
    size: u64,
}

fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

fn walk_local(
    root: &Path,
    cancel: &CancellationToken,
) -> Result<(Vec<Item>, Vec<String>), SshError> {
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    fn go(
        base: &Path,
        dir: &Path,
        depth: usize,
        cancel: &CancellationToken,
        files: &mut Vec<Item>,
        dirs: &mut Vec<String>,
    ) -> Result<(), SshError> {
        if cancel.is_cancelled() {
            return Err(SshError::Cancelled);
        }
        if depth > MAX_WALK_DEPTH {
            return Err(SshError::Protocol(
                "folder nesting exceeds maximum depth".into(),
            ));
        }
        for entry in std::fs::read_dir(dir)? {
            if cancel.is_cancelled() {
                return Err(SshError::Cancelled);
            }
            if files.len() + dirs.len() >= MAX_WALK_ITEMS {
                return Err(SshError::Protocol(
                    "folder contains too many items to transfer at once".into(),
                ));
            }
            let entry = entry?;
            let path = entry.path();
            let ft = entry.file_type()?;
            if ft.is_symlink() {
                continue;
            }
            let meta = entry.metadata()?;
            if is_reparse_point(&meta) {
                continue;
            }
            let rel = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if meta.is_dir() {
                dirs.push(rel);
                go(base, &path, depth + 1, cancel, files, dirs)?;
            } else if meta.is_file() {
                files.push(Item {
                    rel,
                    size: meta.len(),
                });
            }
        }
        Ok(())
    }
    go(root, root, 0, cancel, &mut files, &mut dirs)?;
    Ok((files, dirs))
}

async fn walk_remote(
    sftp: &SftpSession,
    root: &str,
    cancel: &CancellationToken,
) -> Result<(Vec<Item>, Vec<String>), SshError> {
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    let mut stack = vec![(String::new(), 0usize)];
    while let Some((rel_dir, depth)) = stack.pop() {
        if cancel.is_cancelled() {
            return Err(SshError::Cancelled);
        }
        if depth > MAX_WALK_DEPTH {
            return Err(SshError::Protocol(
                "remote folder nesting exceeds maximum depth".into(),
            ));
        }
        let dir = if rel_dir.is_empty() {
            root.to_string()
        } else {
            join(root, &rel_dir)
        };
        for raw in sftp.read_dir(&dir).await.map_err(sftp_err)? {
            if cancel.is_cancelled() {
                return Err(SshError::Cancelled);
            }
            let name = raw.file_name();
            if name == "." || name == ".." {
                continue;
            }
            // Reject malicious filenames outright during download rather than skipping silently.
            validate_entry_name(&name)?;
            if files.len() + dirs.len() >= MAX_WALK_ITEMS {
                return Err(SshError::Protocol(
                    "remote folder contains too many items to download at once".into(),
                ));
            }
            let rel = if rel_dir.is_empty() {
                name
            } else {
                format!("{rel_dir}/{name}")
            };
            let meta = raw.metadata();
            match kind_of(raw.file_type()) {
                EntryKind::Dir => {
                    dirs.push(rel.clone());
                    stack.push((rel, depth + 1));
                }
                EntryKind::File => files.push(Item {
                    rel,
                    size: meta.size.unwrap_or(0),
                }),
                // Symlinks are followed only if they point at regular files.
                EntryKind::Symlink => {
                    if let Ok(m) = sftp.metadata(join(root, &rel)).await {
                        if m.file_type() == FileType::File {
                            files.push(Item {
                                rel,
                                size: m.size.unwrap_or(0),
                            });
                        }
                    }
                }
                EntryKind::Other => {}
            }
        }
    }
    Ok((files, dirs))
}

/// Picks the destination name for `name` in a folder according to `policy`.
/// Returns `None` to skip.
async fn resolve_name<F, Fut>(name: &str, policy: Conflict, exists: F) -> Option<String>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    if !exists(name.to_string()).await {
        return Some(name.to_string());
    }
    match policy {
        Conflict::Overwrite => Some(name.to_string()),
        Conflict::Skip => None,
        Conflict::Rename => {
            for n in 1..10_000 {
                let candidate = numbered(name, n);
                if !exists(candidate.clone()).await {
                    return Some(candidate);
                }
            }
            None
        }
    }
}

/// Uploads a local file or folder into `remote_dir`. Returns the remote path
/// of the copied item.
pub async fn upload(
    sftp: &SftpSession,
    local: &Path,
    remote_dir: &str,
    policy: Conflict,
    cancel: &CancellationToken,
    progress: &(dyn Fn(Progress) + Send + Sync),
) -> Result<Option<String>, SshError> {
    let name = local
        .file_name()
        .ok_or_else(|| SshError::Protocol(format!("{} has no file name", local.display())))?
        .to_string_lossy()
        .into_owned();
    let meta = tokio::fs::metadata(local).await?;
    let is_dir = meta.is_dir();
    if !is_dir && !meta.is_file() {
        return Err(SshError::Protocol(format!(
            "{} is not a regular file or folder",
            local.display()
        )));
    }

    // A folder that already exists is merged into; its files follow the policy.
    let exists =
        |n: String| async move { sftp.try_exists(join(remote_dir, &n)).await.unwrap_or(false) };
    let target_name = if is_dir && policy != Conflict::Rename {
        name.clone()
    } else {
        match resolve_name(&name, policy, exists).await {
            Some(n) => n,
            None => {
                progress(Progress {
                    skipped: 1,
                    ..Default::default()
                });
                return Ok(None);
            }
        }
    };
    let target = join(remote_dir, &target_name);

    let (items, dirs) = if is_dir {
        let local = local.to_path_buf();
        let cancel_walk = cancel.clone();
        tokio::task::spawn_blocking(move || walk_local(&local, &cancel_walk))
            .await
            .map_err(|e| SshError::Protocol(e.to_string()))??
    } else {
        (
            vec![Item {
                rel: String::new(),
                size: meta.len(),
            }],
            Vec::new(),
        )
    };

    let mut p = Progress {
        total: items.iter().fold(0u64, |acc, i| acc.saturating_add(i.size)),
        files_total: items.len() as u32,
        ..Default::default()
    };
    progress(p);

    if is_dir {
        if !sftp.try_exists(&target).await.unwrap_or(false) {
            sftp.create_dir(&target).await.map_err(sftp_err)?;
        }
        for d in &dirs {
            let path = join(&target, d);
            if !sftp.try_exists(&path).await.unwrap_or(false) {
                sftp.create_dir(&path).await.map_err(sftp_err)?;
            }
        }
    }

    for item in &items {
        if cancel.is_cancelled() {
            return Err(SshError::Cancelled);
        }
        let (src, dest) = if is_dir {
            let src = item
                .rel
                .split('/')
                .fold(local.to_path_buf(), |acc, part| acc.join(part));
            let dir = join(&target, &parent_rel(&item.rel));
            let file = last_rel(&item.rel);
            let exists = |n: String| {
                let dir = dir.clone();
                async move { sftp.try_exists(join(&dir, &n)).await.unwrap_or(false) }
            };
            match resolve_name(&file, policy, exists).await {
                Some(n) => (src, join(&dir, &n)),
                None => {
                    p.skipped += 1;
                    p.total = p.total.saturating_sub(item.size);
                    progress(p);
                    continue;
                }
            }
        } else {
            (local.to_path_buf(), target.clone())
        };
        copy_up(sftp, &src, &dest, cancel, &mut p, progress).await?;
        p.files_done += 1;
        progress(p);
    }
    Ok(Some(target))
}

fn parent_rel(rel: &str) -> String {
    rel.rfind('/')
        .map(|i| rel[..i].to_string())
        .unwrap_or_default()
}

fn last_rel(rel: &str) -> String {
    rel.rsplit('/').next().unwrap_or(rel).to_string()
}

async fn copy_up(
    sftp: &SftpSession,
    src: &Path,
    dest: &str,
    cancel: &CancellationToken,
    p: &mut Progress,
    progress: &(dyn Fn(Progress) + Send + Sync),
) -> Result<(), SshError> {
    let mut input = tokio::fs::File::open(src).await?;
    let overwriting = sftp.try_exists(dest).await.unwrap_or(false);
    // Write to a remote temp file when overwriting so cancellation or error
    // never destroys the pre-existing file on the server.
    let temp = if overwriting {
        let dir = parent(dest);
        let candidate = join(&dir, &format!(".hikari-{}.part", random_hex()));
        match sftp.create(&candidate).await {
            Ok(f) => Some((candidate, f)),
            Err(_) => None,
        }
    } else {
        None
    };

    let (write_path, mut output, is_temp) = match temp {
        Some((path, f)) => (path, f, true),
        None => (
            dest.to_string(),
            sftp.create(dest).await.map_err(sftp_err)?,
            false,
        ),
    };

    let mut buf = vec![0u8; CHUNK];
    let copy_res: Result<(), SshError> = async {
        loop {
            if cancel.is_cancelled() {
                return Err(SshError::Cancelled);
            }
            let n = input.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            output.write_all(&buf[..n]).await?;
            p.bytes = p.bytes.saturating_add(n as u64);
            progress(*p);
        }
        output.shutdown().await?;
        Ok(())
    }
    .await;

    drop(output);
    if let Err(e) = copy_res {
        // Only remove the file we created: temp file or brand-new destination.
        if is_temp || !overwriting {
            let _ = sftp.remove_file(&write_path).await;
        }
        return Err(e);
    }

    if is_temp {
        if sftp.rename(&write_path, dest).await.is_err() {
            // Older SFTP v3 servers reject rename over an existing path;
            // fall back to remove + rename now that the upload is complete.
            let _ = sftp.remove_file(dest).await;
            if let Err(e) = sftp.rename(&write_path, dest).await {
                let _ = sftp.remove_file(&write_path).await;
                return Err(sftp_err(e));
            }
        }
    }
    Ok(())
}

/// Downloads a remote file or folder into `local_dir`. Returns the local
/// path of the copied item.
pub async fn download(
    sftp: &SftpSession,
    remote: &str,
    local_dir: &Path,
    policy: Conflict,
    cancel: &CancellationToken,
    progress: &(dyn Fn(Progress) + Send + Sync),
) -> Result<Option<PathBuf>, SshError> {
    let trimmed = remote.trim_end_matches('/');
    let name = last_rel(trimmed);
    validate_entry_name(&name)?;
    let canonical_root = tokio::fs::canonicalize(local_dir).await?;

    let meta = sftp.metadata(remote).await.map_err(sftp_err)?;
    let is_dir = meta.file_type() == FileType::Dir;
    if !is_dir && meta.file_type() != FileType::File {
        return Err(SshError::Protocol(format!(
            "{remote} is not a regular file or folder"
        )));
    }

    let exists = |n: String| async move { local_dir.join(n).exists() };
    let target_name = if is_dir && policy != Conflict::Rename {
        name.clone()
    } else {
        match resolve_name(&name, policy, exists).await {
            Some(n) => n,
            None => {
                progress(Progress {
                    skipped: 1,
                    ..Default::default()
                });
                return Ok(None);
            }
        }
    };
    validate_entry_name(&target_name)?;
    let target = canonical_root.join(&target_name);

    let (items, dirs) = if is_dir {
        walk_remote(sftp, remote, cancel).await?
    } else {
        (
            vec![Item {
                rel: String::new(),
                size: meta.size.unwrap_or(0),
            }],
            Vec::new(),
        )
    };
    let mut p = Progress {
        total: items.iter().fold(0u64, |acc, i| acc.saturating_add(i.size)),
        files_total: items.len() as u32,
        ..Default::default()
    };
    progress(p);

    if is_dir {
        tokio::fs::create_dir_all(&target).await?;
        ensure_within_dir(&canonical_root, &target)?;
        for d in &dirs {
            let mut dir_path = target.clone();
            for part in d.split('/').filter(|s| !s.is_empty()) {
                validate_entry_name(part)?;
                dir_path.push(part);
            }
            tokio::fs::create_dir_all(&dir_path).await?;
            ensure_within_dir(&canonical_root, &dir_path)?;
        }
    }

    for item in &items {
        if cancel.is_cancelled() {
            return Err(SshError::Cancelled);
        }
        let (src, dest) = if is_dir {
            let mut dir = target.clone();
            for part in parent_rel(&item.rel).split('/').filter(|s| !s.is_empty()) {
                validate_entry_name(part)?;
                dir.push(part);
            }
            ensure_within_dir(&canonical_root, &dir)?;
            let file = last_rel(&item.rel);
            validate_entry_name(&file)?;
            let check = dir.clone();
            let exists = move |n: String| {
                let check = check.clone();
                async move { check.join(n).exists() }
            };
            match resolve_name(&file, policy, exists).await {
                Some(n) => {
                    validate_entry_name(&n)?;
                    (join(remote, &item.rel), dir.join(n))
                }
                None => {
                    p.skipped += 1;
                    p.total = p.total.saturating_sub(item.size);
                    progress(p);
                    continue;
                }
            }
        } else {
            (remote.to_string(), target.clone())
        };
        if let Some(parent) = dest.parent() {
            ensure_within_dir(&canonical_root, parent)?;
        }
        copy_down(sftp, &src, &dest, cancel, &mut p, progress).await?;
        p.files_done += 1;
        progress(p);
    }
    Ok(Some(target))
}

fn atomic_replace(src: &Path, dst: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let src_w: Vec<u16> = src
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let dst_w: Vec<u16> = dst
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let ok = unsafe {
            MoveFileExW(
                src_w.as_ptr(),
                dst_w.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(src, dst)
    }
}

async fn copy_down(
    sftp: &SftpSession,
    src: &str,
    dest: &Path,
    cancel: &CancellationToken,
    p: &mut Progress,
    progress: &(dyn Fn(Progress) + Send + Sync),
) -> Result<(), SshError> {
    let mut input = sftp.open(src).await.map_err(sftp_err)?;
    // Write to a unique temporary file opened with create_new(true) so
    // concurrent downloads cannot collide and symlinks are never followed.
    let partial = dest.with_file_name(format!(".hikari-{}.part", random_hex()));
    let mut output = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&partial)
        .await?;
    let mut buf = vec![0u8; CHUNK];
    let copy_res: Result<(), SshError> = async {
        loop {
            if cancel.is_cancelled() {
                return Err(SshError::Cancelled);
            }
            let n = input.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            output.write_all(&buf[..n]).await?;
            p.bytes = p.bytes.saturating_add(n as u64);
            progress(*p);
        }
        output.flush().await?;
        output.sync_all().await?;
        Ok(())
    }
    .await;
    drop(output);

    if let Err(e) = copy_res {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(e);
    }
    let partial_move = partial.clone();
    let dest_move = dest.to_path_buf();
    let replace_res =
        tokio::task::spawn_blocking(move || atomic_replace(&partial_move, &dest_move))
            .await
            .map_err(|e| SshError::Protocol(e.to_string()))?;
    if let Err(e) = replace_res {
        let _ = tokio::fs::remove_file(&partial).await;
        return Err(e.into());
    }
    Ok(())
}

/// Seconds since the Unix epoch for a local file, for listings.
pub fn local_mtime(path: &Path) -> Option<u64> {
    std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(join("/home/me", "a.txt"), "/home/me/a.txt");
        assert_eq!(join("/", "etc"), "/etc");
        assert_eq!(join("/x/", "y"), "/x/y");
        assert_eq!(parent("/home/me/a.txt"), "/home/me");
        assert_eq!(parent("/home"), "/");
        assert_eq!(parent("/home/me/"), "/home");
    }

    #[test]
    fn numbering() {
        assert_eq!(numbered("report.txt", 1), "report (1).txt");
        assert_eq!(numbered("archive.tar.gz", 2), "archive.tar (2).gz");
        assert_eq!(numbered(".bashrc", 1), ".bashrc (1)");
        assert_eq!(numbered("Makefile", 3), "Makefile (3)");
    }

    #[test]
    fn modes() {
        assert_eq!(mode_string(0o755), "rwxr-xr-x");
        assert_eq!(mode_string(0o640), "rw-r-----");
    }

    #[test]
    fn rejects_unsafe_entry_names() {
        for bad in [
            "",
            ".",
            "..",
            "../evil",
            r"..\..\Startup\evil.bat",
            r"C:\Windows\evil.dll",
            "a/b",
            "a\\b",
            "file:ads",
            "CON",
            "nul.txt",
            "LPT1",
            "trail ",
            "trail.",
            "a\0b",
            "a\nb",
        ] {
            assert!(validate_entry_name(bad).is_err(), "should reject {bad:?}");
        }
        for good in ["report.txt", ".bashrc", "archive (1).tar.gz", "日本語.txt"] {
            assert!(validate_entry_name(good).is_ok(), "should allow {good:?}");
        }
    }
}
