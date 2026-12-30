use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::error::{Error, Result};
use crate::model::{
    AppManifest, DataCandidate, ExeCandidate, ExternalCandidate, SourceInspection, StorageEntry,
    StorageKind, StorageReport,
};
use crate::util::{display_path, expand_tilde, path_size, read_json, slugify};

#[derive(Debug, Clone)]
pub struct PlatformDirs {
    pub home: PathBuf,
    pub config: PathBuf,
    pub data: PathBuf,
    pub data_local: PathBuf,
    pub cache: PathBuf,
}

impl PlatformDirs {
    pub fn from_system() -> Result<Self> {
        let base = directories::BaseDirs::new()
            .ok_or_else(|| Error::msg("Could not determine the current user's home folder"))?;
        Ok(Self {
            home: base.home_dir().to_path_buf(),
            config: base.config_dir().to_path_buf(),
            data: base.data_dir().to_path_buf(),
            data_local: base.data_local_dir().to_path_buf(),
            cache: base.cache_dir().to_path_buf(),
        })
    }

    /// Preferred folder for the portable library when the user has not chosen one yet.
    pub fn default_library_dir(&self) -> PathBuf {
        self.home.join("Contained Library")
    }

    fn external_bases(&self) -> Vec<(&'static str, &Path)> {
        let mut out: Vec<(&'static str, &Path)> = Vec::new();
        for (label, path) in [
            ("Config", self.config.as_path()),
            ("App data", self.data.as_path()),
            ("Local app data", self.data_local.as_path()),
            ("Cache", self.cache.as_path()),
            ("Home", self.home.as_path()),
        ] {
            if !out.iter().any(|(_, existing)| *existing == path) {
                out.push((label, path));
            }
        }
        out
    }
}

/// Plausible folder names an app might use for config/data/cache under the platform dirs.
fn external_name_variants(id: &str, name: &str, exe_stem: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut push = |raw: &str| {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed == "."
            || trimmed == ".."
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains("..")
        {
            return;
        }
        // Generic launcher names would match folders that belong to other programs.
        let lower = trimmed.to_lowercase();
        if matches!(
            lower.as_str(),
            "app" | "bin" | "launcher" | "main" | "run" | "start"
        ) {
            return;
        }
        let key = if cfg!(target_os = "linux") {
            trimmed.to_string()
        } else {
            lower
        };
        if seen.insert(key) {
            out.push(trimmed.to_string());
        }
    };
    for raw in [id, name, exe_stem] {
        push(raw);
        push(&raw.to_lowercase());
        if raw.contains(' ') {
            push(&raw.replace(' ', "-").to_lowercase());
            push(&raw.replace(' ', ""));
        }
    }
    out.truncate(8);
    out
}

fn external_candidates(dirs: &PlatformDirs, variants: &[String]) -> Vec<ExternalCandidate> {
    let mut out: Vec<ExternalCandidate> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();
    for (label, base) in dirs.external_bases() {
        for variant in variants {
            // Dotfolders are the only per-app convention directly under home.
            let path = if label == "Home" {
                base.join(format!(".{variant}"))
            } else {
                base.join(variant)
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            let exists = fs::symlink_metadata(&path).is_ok();
            let bytes = if exists { path_size(&path) } else { 0 };
            out.push(ExternalCandidate {
                label: label.to_string(),
                path: path.to_string_lossy().to_string(),
                display_path: display_path(&path, &dirs.home),
                exists,
                bytes,
            });
        }
    }
    out
}

fn exe_stem_of(executable: &str) -> String {
    Path::new(executable)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

fn compute_install_bytes(folder: &Path, data_paths: &[String]) -> u64 {
    WalkDir::new(folder)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            let rel = entry
                .path()
                .strip_prefix(folder)
                .unwrap_or(Path::new(""))
                .to_string_lossy()
                .replace('\\', "/");
            if rel == ".contained" || rel.starts_with(".contained/") {
                return false;
            }
            !data_paths
                .iter()
                .any(|data| rel == *data || rel.starts_with(&format!("{data}/")))
        })
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.depth() > 0)
        .filter_map(|entry| entry.metadata().ok())
        .filter(|meta| !meta.is_dir())
        .map(|meta| meta.len())
        .sum()
}

/// Inspects everything an app keeps inside its portable folder and in standard OS data dirs.
pub fn scan_storage(manifest: &AppManifest, folder: &Path, dirs: &PlatformDirs) -> StorageReport {
    let scanned_at = crate::util::now_rfc3339();
    let mut entries: Vec<StorageEntry> = Vec::new();
    let data_paths = manifest.data_paths.clone();
    let install_bytes = compute_install_bytes(folder, &data_paths);
    let metadata_dir = folder.join(".contained");
    let metadata_bytes = path_size(&metadata_dir);

    entries.push(StorageEntry {
        path: folder.to_string_lossy().to_string(),
        display_path: "App folder".into(),
        label: "Application files".into(),
        kind: StorageKind::Install,
        bytes: install_bytes,
        exists: true,
        deletable: false,
    });
    entries.push(StorageEntry {
        path: metadata_dir.to_string_lossy().to_string(),
        display_path: ".contained".into(),
        label: "Contained metadata".into(),
        kind: StorageKind::Metadata,
        bytes: metadata_bytes,
        exists: true,
        deletable: false,
    });

    let mut in_folder_bytes = 0u64;
    for rel in &data_paths {
        let abs = folder.join(rel);
        let exists = fs::symlink_metadata(&abs).is_ok();
        let bytes = if exists { path_size(&abs) } else { 0 };
        if exists {
            in_folder_bytes += bytes;
            entries.push(StorageEntry {
                path: abs.to_string_lossy().to_string(),
                display_path: format!("./{rel}"),
                label: format!("In-folder data · {rel}"),
                kind: StorageKind::InFolder,
                bytes,
                exists: true,
                deletable: true,
            });
        }
    }

    let exe_stem = exe_stem_of(&manifest.executable);
    let variants = external_name_variants(&manifest.id, &manifest.name, &exe_stem);
    let candidates = external_candidates(dirs, &variants);
    let mut outside_bytes = 0u64;
    let mut watched: Vec<String> = Vec::new();
    for candidate in &candidates {
        watched.push(candidate.display_path.clone());
        let inside_folder = Path::new(&candidate.path).starts_with(folder);
        if candidate.exists && !inside_folder {
            outside_bytes += candidate.bytes;
            entries.push(StorageEntry {
                path: candidate.path.clone(),
                display_path: candidate.display_path.clone(),
                label: format!(
                    "{} · {}",
                    candidate.label,
                    Path::new(&candidate.path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("data")
                ),
                kind: StorageKind::Outside,
                bytes: candidate.bytes,
                exists: true,
                deletable: true,
            });
        }
    }

    let total_bytes = install_bytes + metadata_bytes + in_folder_bytes + outside_bytes;
    StorageReport {
        app_id: manifest.id.clone(),
        entries,
        install_bytes,
        metadata_bytes,
        in_folder_bytes,
        outside_bytes,
        total_bytes,
        watched,
        scanned_at,
    }
}

fn known_data_names() -> &'static [&'static str] {
    &[
        "data",
        "userdata",
        "user-data",
        "profile",
        "portable",
        "saves",
        "config",
        "settings",
        "plugins",
        "cache",
        "logs",
    ]
}

fn version_hint(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_digit() {
            let start = i;
            let mut dots = 0;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                if chars[i] == '.' {
                    dots += 1;
                }
                i += 1;
            }
            if dots >= 1 {
                let candidate: String = chars[start..i].iter().collect();
                let trimmed = candidate.trim_matches('.').trim_end_matches('.');
                if !trimmed.is_empty() && trimmed.contains('.') {
                    return trimmed.to_string();
                }
            }
        } else {
            i += 1;
        }
    }
    "1.0.0".into()
}

fn is_executable_candidate(path: &Path, meta: &fs::Metadata) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if name.starts_with('.') {
        return false;
    }
    let lower = name.to_lowercase();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if matches!(
        ext.as_str(),
        "exe" | "appimage" | "sh" | "bat" | "cmd" | "bin" | "run" | "com"
    ) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 != 0
            && !lower.ends_with(".so")
            && !lower.ends_with(".dll")
        {
            return true;
        }
    }
    false
}

fn exe_rank(rel: &str, folder_name: &str) -> i32 {
    let lower = rel.to_lowercase();
    let mut score = 0;
    if !lower.contains('/') {
        score += 20;
    }
    let depth = lower.matches('/').count() as i32;
    score -= depth * 2;
    let ext = Path::new(rel)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    #[cfg(windows)]
    let ext_score = match ext.as_str() {
        "exe" => 40,
        "bat" | "cmd" => 20,
        _ => 0,
    };
    #[cfg(not(windows))]
    let ext_score = match ext.as_str() {
        "appimage" => 40,
        "sh" => 25,
        "exe" => 15,
        "bin" | "run" => 10,
        _ => 12,
    };
    score += ext_score;
    let folder_slug = slugify(folder_name);
    let file_slug = slugify(
        Path::new(rel)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(""),
    );
    if !folder_slug.is_empty()
        && (file_slug.contains(&folder_slug) || folder_slug.contains(&file_slug))
    {
        score += 30;
    }
    score
}

pub fn is_managed(folder: &Path) -> bool {
    let manifest = read_json::<AppManifest>(&folder.join(".contained").join("app.json"));
    matches!(manifest, Ok(Some(_)))
}

/// Launchable files inside `root`, most likely main executable first.
pub fn list_executables(root: &Path, app_name: &str) -> Vec<ExeCandidate> {
    let mut found: Vec<(i32, ExeCandidate)> = Vec::new();
    for entry in WalkDir::new(root)
        .min_depth(1)
        .max_depth(5)
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            entry.depth() == 0
                || !(entry.file_type().is_dir()
                    && matches!(
                        name.as_str(),
                        ".contained" | ".git" | "node_modules" | "data" | "cache" | "logs"
                    ))
        })
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_file())
        // Paths are stored with `/`, so this name would point at a different file.
        .filter(|entry| !entry.file_name().to_string_lossy().contains('\\'))
    {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !is_executable_candidate(entry.path(), &meta) {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(root)
            .unwrap_or(entry.path())
            .to_string_lossy()
            .replace('\\', "/");
        found.push((
            exe_rank(&rel, app_name),
            ExeCandidate {
                name: entry.file_name().to_string_lossy().to_string(),
                size_bytes: meta.len(),
                path: rel,
            },
        ));
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
    found.into_iter().take(40).map(|(_, exe)| exe).collect()
}

/// `Notes-3.2.1-linux-x64` reads as `Notes`.
pub fn friendly_name(raw: &str) -> String {
    let words: Vec<&str> = raw
        .split(['-', '_', ' '])
        .filter(|word| !word.is_empty())
        .take_while(|word| {
            let lower = word.to_lowercase();
            let digits = lower.strip_prefix('v').unwrap_or(&lower);
            !(digits.starts_with(|c: char| c.is_ascii_digit()) && digits.contains('.'))
                && !matches!(
                    lower.as_str(),
                    "linux"
                        | "windows"
                        | "win"
                        | "win32"
                        | "win64"
                        | "macos"
                        | "x64"
                        | "x86"
                        | "amd64"
                        | "arm64"
                        | "aarch64"
                        | "portable"
                )
        })
        .collect();
    if words.is_empty() {
        raw.to_string()
    } else {
        words.join(" ")
    }
}

fn is_appimage(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("appimage"))
}

/// Inspects a folder (or an executable's parent folder) before adding it to the library.
pub fn inspect_source(raw_path: &str, dirs: &PlatformDirs) -> Result<SourceInspection> {
    let expanded = expand_tilde(raw_path, &dirs.home);
    let selected = fs::canonicalize(&expanded)
        .map_err(|_| Error::msg(format!("Path not found: {}", expanded.to_string_lossy())))?;
    if selected.is_file() && is_appimage(&selected) {
        return Ok(inspect_single_file(&selected, dirs));
    }
    let (source_dir, selected_file) = if selected.is_file() {
        let parent = selected
            .parent()
            .ok_or_else(|| Error::msg("Executable has no parent folder"))?;
        (parent.to_path_buf(), Some(selected))
    } else {
        (selected, None)
    };
    let home = fs::canonicalize(&dirs.home).unwrap_or(dirs.home.clone());
    if home.starts_with(&source_dir) {
        return Err(Error::msg(
            "That folder contains your whole home folder. Move the app into its own folder first.",
        ));
    }
    let folder_name = source_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Portable App")
        .to_string();
    let suggested_name = friendly_name(&folder_name);
    let already_managed = is_managed(&source_dir);
    let executables = list_executables(&source_dir, &suggested_name);

    let selected_rel = selected_file.and_then(|file| {
        file.strip_prefix(&source_dir)
            .ok()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
    });
    let suggested_executable = selected_rel
        .filter(|rel| executables.iter().any(|e| &e.path == rel))
        .or_else(|| executables.first().map(|e| e.path.clone()));

    let total_bytes = path_size(&source_dir);

    let mut in_folder_data: Vec<DataCandidate> = Vec::new();
    let mut seen_lower: HashSet<String> = HashSet::new();
    let known = known_data_names();
    // Existing folders with data-like names come straight from the source folder.
    let mut children: Vec<(i32, String, PathBuf)> = Vec::new();
    if let Ok(read_dir) = fs::read_dir(&source_dir) {
        for child in read_dir.filter_map(|c| c.ok()) {
            let name = child.file_name().to_string_lossy().to_string();
            let lower = name.to_lowercase();
            if let Some(pos) = known.iter().position(|k| *k == lower) {
                if child.path().is_dir() {
                    children.push((pos as i32, name, child.path()));
                }
            }
        }
    }
    children.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    for (_, name, path) in children {
        if seen_lower.insert(name.to_lowercase()) {
            in_folder_data.push(DataCandidate {
                path: name,
                bytes: path_size(&path),
                exists: true,
            });
        }
    }
    if !seen_lower.contains("data") {
        in_folder_data.insert(
            0,
            DataCandidate {
                path: "data".into(),
                bytes: 0,
                exists: false,
            },
        );
    }

    let exe_stem = suggested_executable
        .as_deref()
        .map(exe_stem_of)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| folder_name.clone());
    let variants = external_name_variants(&slugify(&suggested_name), &suggested_name, &exe_stem);
    let external_data = external_candidates(dirs, &variants);

    Ok(SourceInspection {
        source_dir: source_dir.to_string_lossy().to_string(),
        name: suggested_name,
        version: version_hint(&folder_name),
        executables,
        suggested_executable,
        in_folder_data,
        external_data,
        total_bytes,
        already_managed,
        in_library: false,
    })
}

/// An AppImage is the whole app, so its neighbours in e.g. Downloads are not part of it.
fn inspect_single_file(file: &Path, dirs: &PlatformDirs) -> SourceInspection {
    let file_name = file
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let stem = exe_stem_of(&file_name);
    let name = friendly_name(&stem);
    let size = path_size(file);
    SourceInspection {
        source_dir: file.to_string_lossy().to_string(),
        version: version_hint(&stem),
        executables: vec![ExeCandidate {
            path: file_name.clone(),
            name: file_name.clone(),
            size_bytes: size,
        }],
        suggested_executable: Some(file_name),
        in_folder_data: vec![DataCandidate {
            path: "data".into(),
            bytes: 0,
            exists: false,
        }],
        external_data: external_candidates(
            dirs,
            &external_name_variants(&slugify(&name), &name, ""),
        ),
        total_bytes: size,
        already_managed: false,
        in_library: false,
        name,
    }
}
