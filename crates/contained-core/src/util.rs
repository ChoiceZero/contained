use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{SecondsFormat, Utc};
use uuid::Uuid;
use walkdir::WalkDir;

use crate::error::{Error, Result};

pub fn now_rfc3339() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

pub fn short_id() -> String {
    Uuid::new_v4().simple().to_string()[..8].to_string()
}

/// Turns an app name into a safe folder name.
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "app".into()
    } else {
        out
    }
}

/// Normalizes a relative path to `/` separators and rejects traversal or absolute paths.
pub fn normalize_rel_path(raw: &str) -> std::result::Result<String, String> {
    let replaced = raw.trim().replace('\\', "/");
    if replaced.starts_with('/') {
        return Err("Path must be relative to the app folder".into());
    }
    let bytes = replaced.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err("Path must be relative to the app folder".into());
    }
    let mut parts = Vec::new();
    for part in replaced.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err("Path must not contain '..'".into());
        }
        if part.contains('\0') {
            return Err("Path contains invalid characters".into());
        }
        parts.push(part);
    }
    if parts.is_empty() {
        Err("Path cannot point at the app folder itself".into())
    } else {
        Ok(parts.join("/"))
    }
}

pub fn normalize_data_paths(paths: &[String]) -> std::result::Result<Vec<String>, String> {
    let mut normalized: Vec<String> = Vec::new();
    for raw in paths {
        let path = normalize_rel_path(raw)?;
        if path == ".contained" || path.starts_with(".contained/") {
            return Err("The .contained folder is reserved for Contained metadata".into());
        }
        if !normalized.contains(&path) {
            normalized.push(path);
        }
    }
    // Drop nested paths so the same bytes are never counted twice.
    let snapshot = normalized.clone();
    normalized.retain(|candidate| {
        !snapshot
            .iter()
            .any(|other| other != candidate && candidate.starts_with(&format!("{other}/")))
    });
    Ok(normalized)
}

pub fn validate_app_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.starts_with('.')
        || id.contains('/')
        || id.contains('\\')
        || id.contains("..")
        // Windows reads `C:name` as a path on that drive.
        || (cfg!(windows) && id.as_bytes().get(1) == Some(&b':'))
    {
        return Err(Error::msg(format!("Invalid app id '{id}'")));
    }
    Ok(())
}

/// Replaces path separators and control characters so a remote asset name is safe on disk.
pub fn sanitize_file_name(raw: &str) -> String {
    let name = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("download.bin")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+') {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    let trimmed = name.trim_matches('.').to_string();
    if trimmed.is_empty() {
        "download.bin".into()
    } else {
        trimmed
    }
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", short_id()));
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    if let Err(first) = fs::rename(&tmp, path) {
        // Windows refuses to rename over an existing file.
        if path.exists() {
            fs::remove_file(path)?;
            fs::rename(&tmp, path)?;
        } else {
            let _ = fs::remove_file(&tmp);
            return Err(first.into());
        }
    }
    Ok(())
}

pub fn display_path(path: &Path, home: &Path) -> String {
    let rendered = match path.strip_prefix(home) {
        Ok(rel) if rel.as_os_str().is_empty() => "~".to_string(),
        Ok(rel) => format!("~/{}", rel.to_string_lossy().replace('\\', "/")),
        Err(_) => path.to_string_lossy().replace('\\', "/"),
    };
    rendered
}

/// Byte size of a file or folder. Symlinks are measured, not followed.
pub fn path_size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    WalkDir::new(path)
        .follow_links(false)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.depth() > 0)
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| !meta.is_dir())
        .map(|meta| meta.len())
        .sum()
}

pub fn remove_path(path: &Path) -> Result<()> {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return Ok(());
    };
    if meta.is_dir() && !meta.file_type().is_symlink() {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Copies one file or symlink, creating parent folders. Symlinks stay symlinks on Unix.
pub fn copy_entry(src: &Path, dst: &Path) -> Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::symlink_metadata(src)?.file_type().is_symlink() {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(fs::read_link(src)?, dst)?;
            return Ok(());
        }
        // Following it could copy a folder into itself forever.
        #[cfg(not(unix))]
        if src.is_dir() {
            return Err(Error::msg(format!(
                "Cannot copy {}: it is a link to another folder",
                src.display()
            )));
        }
    }
    fs::copy(src, dst)?;
    Ok(())
}

/// Copies a folder, leaving out any top-level `.contained` metadata.
pub fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in WalkDir::new(src).min_depth(1) {
        let entry = entry.map_err(|err| Error::msg(format!("Could not read {src:?}: {err}")))?;
        let rel = entry.path().strip_prefix(src).unwrap_or(Path::new(""));
        if rel.starts_with(".contained") {
            continue;
        }
        if entry.file_type().is_dir() {
            fs::create_dir_all(dst.join(rel))?;
        } else {
            copy_entry(entry.path(), &dst.join(rel))?;
        }
    }
    Ok(())
}

/// Whether `path`, or its closest existing parent, lies in `root` once links are followed.
pub fn stays_inside(root: &Path, path: &Path) -> bool {
    let Ok(root) = fs::canonicalize(root) else {
        return false;
    };
    path.ancestors()
        .find_map(|part| fs::canonicalize(part).ok())
        .is_some_and(|real| real.starts_with(root))
}

/// Copies a file, symlink or folder.
pub fn copy_path(src: &Path, dst: &Path) -> Result<()> {
    if fs::symlink_metadata(src)?.is_dir() {
        copy_tree(src, dst)
    } else {
        copy_entry(src, dst)
    }
}

/// Every file below `root` as a `/`-separated relative path, without Contained metadata.
pub fn list_files(root: &Path) -> Vec<String> {
    WalkDir::new(root)
        .min_depth(1)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter(|entry| !entry.file_type().is_dir())
        .filter_map(|entry| {
            let rel = entry.path().strip_prefix(root).ok()?;
            let name = rel.to_string_lossy();
            (!rel.starts_with(".contained")).then(|| {
                // On Linux a backslash is part of the name.
                if cfg!(windows) {
                    name.replace('\\', "/")
                } else {
                    name.into_owned()
                }
            })
        })
        .collect()
}

/// Downloaded and copied binaries often arrive without the executable bit.
pub fn make_executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path)?.permissions().mode();
        fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o755))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

pub fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value)?;
    atomic_write(path, &bytes)
}

pub fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

/// Like [`read_json`], but moves a damaged file aside as `*.broken` so the app can start.
pub fn read_json_or_default<T: serde::de::DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match read_json(path) {
        Ok(value) => Ok(value.unwrap_or_default()),
        Err(Error::Json(_)) => {
            fs::rename(path, path.with_extension("json.broken"))?;
            Ok(T::default())
        }
        Err(err) => Err(err),
    }
}

pub fn expand_tilde(raw: &str, home: &Path) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        home.to_path_buf()
    } else if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        home.join(rest)
    } else {
        PathBuf::from(trimmed)
    }
}
