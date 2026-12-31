pub mod error;
pub mod model;
mod running;
pub mod storage;
pub mod updates;
pub mod util;

use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use reqwest::blocking::Client;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};

pub use crate::error::{Error, Result};
use crate::model::{
    ActivityEvent, AddAppInput, AppManifest, AppView, Backup, Bootstrap, ImportReport,
    LibrarySummary, MissingApp, ReleaseNotes, Settings, SettingsPatch, SourceInspection,
    StorageKind, SystemInfo, UpdateAppInput, UpdateCheck, UpdateSource,
};
use crate::storage::{inspect_source, scan_storage, PlatformDirs};
use crate::updates::{is_newer, normalize_update_source, update_client, Fetcher, Staged, STAGING};
use crate::util::{
    atomic_write, expand_tilde, make_executable, new_id, normalize_data_paths, normalize_rel_path,
    now_rfc3339, read_json, read_json_or_default, remove_path, slugify, stays_inside,
    validate_app_id, write_json,
};

const MAX_EVENTS: usize = 500;
const BACKUP_VERSION: u32 = 1;
const SELF_UPDATE: &str = "self_update.json";
const CHANGELOG: &str = "changelog.json";

type InstalledApp = (AppManifest, PathBuf);

pub struct Manager {
    data_dir: PathBuf,
    dirs: PlatformDirs,
    settings: Settings,
    events: Vec<ActivityEvent>,
    update_checks: Vec<UpdateCheck>,
    client: Client,
    /// Apps started from here, so files are never replaced or deleted underneath them.
    children: HashMap<String, Vec<Child>>,
}

impl Manager {
    pub fn open(data_dir: PathBuf, dirs: PlatformDirs) -> Result<Self> {
        fs::create_dir_all(&data_dir)?;
        let settings_path = data_dir.join("settings.json");
        let mut settings: Settings = read_json_or_default(&settings_path)?;
        if settings.library_dir.trim().is_empty() {
            settings.library_dir = dirs.default_library_dir().to_string_lossy().to_string();
        }
        let events: Vec<ActivityEvent> = read_json_or_default(&data_dir.join("events.json"))?;
        let update_checks: Vec<UpdateCheck> =
            read_json_or_default(&data_dir.join("update_checks.json"))?;
        let manager = Self {
            data_dir,
            dirs,
            settings,
            events,
            update_checks,
            client: update_client(),
            children: HashMap::new(),
        };
        manager.save_settings()?;
        let library = manager.library_dir();
        // Later on a missing folder is reported instead: its drive may be unplugged.
        if !manager.settings.setup_done {
            fs::create_dir_all(&library)?;
        }
        if library.is_dir() {
            updates::recover(&library)?;
        }
        Ok(manager)
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn library_dir(&self) -> PathBuf {
        expand_tilde(&self.settings.library_dir, &self.dirs.home)
    }

    fn settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    fn events_path(&self) -> PathBuf {
        self.data_dir.join("events.json")
    }

    fn checks_path(&self) -> PathBuf {
        self.data_dir.join("update_checks.json")
    }

    fn save_settings(&self) -> Result<()> {
        write_json(&self.settings_path(), &self.settings)
    }

    fn save_events(&self) -> Result<()> {
        write_json(&self.events_path(), &self.events)
    }

    fn save_checks(&self) -> Result<()> {
        write_json(&self.checks_path(), &self.update_checks)
    }

    fn push_event(
        &mut self,
        kind: &str,
        app_id: Option<&str>,
        app_name: &str,
        message: impl Into<String>,
    ) {
        if !self.settings.statistics {
            return;
        }
        self.events.insert(
            0,
            ActivityEvent {
                id: new_id(),
                kind: kind.to_string(),
                app_id: app_id.map(|s| s.to_string()),
                app_name: app_name.to_string(),
                message: message.into(),
                timestamp: now_rfc3339(),
            },
        );
        self.events.truncate(MAX_EVENTS);
        // What happened stays done. An error here would invite a second try, and the next
        // change saves the history again.
        let _ = self.save_events();
    }

    fn is_running(&mut self, app_id: &str) -> bool {
        let processes = running::processes();
        if let Some(children) = self.children.get_mut(app_id) {
            // A launcher script may exit while the program it started goes on in its group.
            children.retain_mut(|child| {
                matches!(child.try_wait(), Ok(None))
                    || processes.iter().any(|process| process.group == child.id())
            });
            if !children.is_empty() {
                return true;
            }
        }
        // Also covers apps launched before a restart of Contained, or without it.
        let folder = self.library_dir().join(app_id);
        running::uses_folder(&processes, &folder)
    }

    fn ensure_closed(&mut self, app_id: &str, name: &str) -> Result<()> {
        if self.is_running(app_id) {
            return Err(Error::msg(format!("Close {name} first")));
        }
        Ok(())
    }

    fn load_manifest(&self, app_id: &str) -> Result<(AppManifest, PathBuf)> {
        validate_app_id(app_id)?;
        let folder = self.library_dir().join(app_id);
        let mut manifest = read_json::<AppManifest>(&folder.join(".contained").join("app.json"))?
            .ok_or_else(|| Error::AppNotFound(app_id.to_string()))?;
        manifest.data_paths = normalize_data_paths(&manifest.data_paths).map_err(Error::msg)?;
        manifest.id = app_id.to_string();
        Ok((manifest, folder))
    }

    /// Managed apps, plus library folders that are not set up yet.
    fn load_apps(&self) -> Result<(Vec<InstalledApp>, Vec<String>)> {
        let library = self.library_dir();
        let mut apps = Vec::new();
        let mut unmanaged = Vec::new();
        let entries = match fs::read_dir(&library) {
            Ok(entries) => entries,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok((apps, unmanaged)),
            Err(err) => return Err(err.into()),
        };
        for entry in entries.filter_map(|e| e.ok()) {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || !entry.path().is_dir() {
                continue;
            }
            let manifest_path = entry.path().join(".contained").join("app.json");
            if !manifest_path.is_file() {
                unmanaged.push(entry.path().to_string_lossy().to_string());
                continue;
            }
            match read_json::<AppManifest>(&manifest_path) {
                Ok(Some(mut manifest)) => {
                    // Copied folders bring their own manifest, which could point outside the app.
                    let Ok(data_paths) = normalize_data_paths(&manifest.data_paths) else {
                        unmanaged.push(entry.path().to_string_lossy().to_string());
                        continue;
                    };
                    manifest.data_paths = data_paths;
                    // Folder name is the canonical id.
                    manifest.id = name;
                    apps.push((manifest, entry.path()));
                }
                // A damaged manifest is offered for setup again. It must not hide other apps.
                _ => unmanaged.push(entry.path().to_string_lossy().to_string()),
            }
        }
        unmanaged.sort();
        Ok((apps, unmanaged))
    }

    fn app_view(&self, manifest: AppManifest, folder: &Path) -> AppView {
        let storage = scan_storage(&manifest, folder, &self.dirs);
        let folder_bytes = storage.install_bytes + storage.metadata_bytes + storage.in_folder_bytes;
        let executable_exists = normalize_rel_path(&manifest.executable)
            .map(|rel| folder.join(rel).is_file())
            .unwrap_or(false);
        let update = self
            .update_checks
            .iter()
            .find(|check| check.app_id == manifest.id && manifest.update_source.is_some())
            .cloned()
            .map(|mut check| {
                check.available = check.asset_url.is_some()
                    && check
                        .latest_version
                        .as_deref()
                        .is_some_and(|latest| is_newer(latest, &manifest.version));
                check.current_version = manifest.version.clone();
                check
            });
        AppView {
            manifest,
            folder_path: folder.to_string_lossy().to_string(),
            folder_bytes,
            storage,
            update,
            executable_exists,
        }
    }

    pub fn bootstrap(&self) -> Result<Bootstrap> {
        let (mut apps, unmanaged) = self.load_apps()?;
        apps.sort_by(|a, b| {
            a.0.name
                .to_lowercase()
                .cmp(&b.0.name.to_lowercase())
                .then_with(|| a.0.id.cmp(&b.0.id))
        });
        let views: Vec<AppView> = apps
            .into_iter()
            .map(|(manifest, folder)| self.app_view(manifest, &folder))
            .collect();
        let hidden_count = views.iter().filter(|app| app.manifest.hidden).count();
        let total_bytes = views.iter().map(|app| app.folder_bytes).sum();
        let data_bytes = views
            .iter()
            .map(|app| app.storage.in_folder_bytes + app.storage.outside_bytes)
            .sum();
        let outside_bytes = views.iter().map(|app| app.storage.outside_bytes).sum();
        let updates_available = views
            .iter()
            .filter(|app| app.update.as_ref().is_some_and(|check| check.available))
            .count();
        let library = LibrarySummary {
            path: self.library_dir().to_string_lossy().to_string(),
            missing: !self.library_dir().is_dir(),
            app_count: views.len(),
            hidden_count,
            total_bytes,
            data_bytes,
            outside_bytes,
            updates_available,
        };
        Ok(Bootstrap {
            settings: self.settings.clone(),
            apps: views,
            unmanaged,
            events: self.events.clone(),
            library,
            system: SystemInfo {
                os: std::env::consts::OS.to_string(),
                arch: std::env::consts::ARCH.to_string(),
                home_dir: self.dirs.home.to_string_lossy().to_string(),
            },
        })
    }

    pub fn inspect_source(&self, path: &str) -> Result<SourceInspection> {
        let mut found = inspect_source(path, &self.dirs)?;
        let library = fs::canonicalize(self.library_dir()).unwrap_or_default();
        let source = Path::new(&found.source_dir);
        found.in_library = source.is_dir() && source.parent() == Some(library.as_path());
        Ok(found)
    }

    pub fn add_app(&mut self, input: AddAppInput) -> Result<AppView> {
        let name = input.name.trim().to_string();
        if name.is_empty() {
            return Err(Error::msg("App name is required"));
        }
        let version = if input.version.trim().is_empty() {
            "1.0.0".to_string()
        } else {
            input.version.trim().to_string()
        };
        let executable = normalize_rel_path(&input.executable).map_err(Error::msg)?;
        let data_paths = normalize_data_paths(&input.data_paths).map_err(Error::msg)?;
        let update_source = match input.update_source {
            Some(source) => Some(normalize_update_source(source)?),
            None => None,
        };
        let color = normalize_color(&input.color)?;
        let icon = default_icon(&input.icon);
        let args: Vec<String> = input
            .args
            .iter()
            .map(|arg| arg.trim().to_string())
            .filter(|arg| !arg.is_empty())
            .collect();

        let raw_source = expand_tilde(&input.source_dir, &self.dirs.home);
        let source_dir = fs::canonicalize(&raw_source).map_err(|_| {
            Error::msg(format!(
                "Source not found: {}",
                raw_source.to_string_lossy()
            ))
        })?;
        let single_file = source_dir.is_file();
        if storage::is_managed(&source_dir) {
            return Err(Error::msg(
                "This folder is already part of a Contained library",
            ));
        }
        let executable_found = if single_file {
            source_dir
                .file_name()
                .is_some_and(|name| name == executable.as_str())
        } else {
            source_dir.join(&executable).is_file()
        };
        if !executable_found {
            return Err(Error::msg(format!(
                "Executable '{executable}' was not found in the selected folder"
            )));
        }
        let library = self.library_dir();
        fs::create_dir_all(&library)?;
        let library_canon = fs::canonicalize(&library).unwrap_or(library.clone());
        if source_dir == library_canon || library_canon.starts_with(&source_dir) {
            return Err(Error::msg(
                "Choose a portable app folder outside the library folder",
            ));
        }

        let now = now_rfc3339();
        let mut manifest = AppManifest {
            id: String::new(),
            name,
            description: input.description.trim().to_string(),
            version,
            executable,
            args,
            category: default_category(&input.category),
            icon,
            color,
            hidden: false,
            data_paths,
            update_source,
            added_at: now.clone(),
            updated_at: now,
            last_launched_at: None,
            launch_count: 0,
        };
        // A folder dropped into the library is set up where it is.
        if !single_file && source_dir.parent() == Some(library_canon.as_path()) {
            let id = source_dir
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            validate_app_id(&id)?;
            ensure_own_executable(&source_dir, &manifest)?;
            manifest.id = id;
            write_details(&source_dir, &manifest)?;
            return Ok(self.added(manifest, &source_dir));
        }
        let staging = library.join(STAGING).join(new_id());
        let result = (|| {
            if single_file {
                util::copy_path(&source_dir, &staging.join(&manifest.executable))?;
            } else {
                util::copy_tree(&source_dir, &staging)?;
            }
            self.move_in(&staging, manifest)
        })();
        let _ = remove_path(&staging);
        result
    }

    /// Moves finished content into the library under a free id.
    fn move_in(&mut self, content: &Path, mut manifest: AppManifest) -> Result<AppView> {
        ensure_own_executable(content, &manifest)?;
        let library = self.library_dir();
        let base = if manifest.id.is_empty() {
            slugify(&manifest.name)
        } else {
            manifest.id.clone()
        };
        let mut id = base.clone();
        let mut counter = 2;
        while library.join(&id).exists() {
            id = format!("{base}-{counter}");
            counter += 1;
        }
        manifest.id = id;
        write_details(content, &manifest)?;
        // Last, so a failed install leaves nothing behind in the library.
        let folder = library.join(&manifest.id);
        fs::rename(content, &folder)?;
        Ok(self.added(manifest, &folder))
    }

    fn added(&mut self, manifest: AppManifest, folder: &Path) -> AppView {
        self.push_event(
            "installed",
            Some(&manifest.id),
            &manifest.name,
            format!("Added {} to the library", manifest.name),
        );
        self.app_view(manifest, folder)
    }

    pub fn fetcher(&self) -> Fetcher {
        Fetcher {
            client: self.client.clone(),
            library: self.library_dir(),
        }
    }

    /// Adds a downloaded release as a new app that keeps following its source. `saved` brings
    /// the details from a backup, under the same id when that is free.
    pub fn finish_install(
        &mut self,
        name: &str,
        source: UpdateSource,
        saved: Option<AppManifest>,
        staged: Staged,
    ) -> Result<AppView> {
        let source = normalize_update_source(source)?;
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::msg("App name is required"));
        }
        self.ensure_same_library(&staged)?;
        let previous = saved.as_ref().map(|app| app.executable.as_str());
        let executable = updates::pick_executable(&staged.content, name, previous)?;
        updates::record_shipped(&staged.content)?;
        let now = now_rfc3339();
        let details = saved.unwrap_or_else(|| AppManifest {
            id: String::new(),
            name: name.to_string(),
            description: String::new(),
            version: String::new(),
            executable: String::new(),
            args: Vec::new(),
            category: default_category(""),
            icon: default_icon(""),
            color: color_for(name),
            hidden: false,
            data_paths: vec!["data".into()],
            update_source: None,
            added_at: now.clone(),
            updated_at: String::new(),
            last_launched_at: None,
            launch_count: 0,
        });
        self.move_in(
            &staged.content,
            AppManifest {
                version: staged.release.latest_version.clone(),
                executable,
                update_source: Some(source),
                updated_at: now,
                ..details
            },
        )
    }

    pub fn update_app(&mut self, app_id: &str, patch: UpdateAppInput) -> Result<AppView> {
        let (mut manifest, folder) = self.load_manifest(app_id)?;
        let name = patch.name.trim().to_string();
        if name.is_empty() {
            return Err(Error::msg("App name is required"));
        }
        let version = patch.version.trim().to_string();
        if version.is_empty() {
            return Err(Error::msg("Version is required"));
        }
        let executable = normalize_rel_path(&patch.executable).map_err(Error::msg)?;
        if !folder.join(&executable).is_file() {
            return Err(Error::msg(format!(
                "Executable '{executable}' was not found in the app folder"
            )));
        }
        let data_paths = normalize_data_paths(&patch.data_paths).map_err(Error::msg)?;
        let update_source = match patch.update_source {
            Some(source) => Some(normalize_update_source(source)?),
            None => None,
        };
        let previous_version = manifest.version.clone();
        let previous_source = manifest.update_source.clone();
        manifest.name = name;
        manifest.description = patch.description.trim().to_string();
        manifest.version = version;
        manifest.category = default_category(&patch.category);
        manifest.icon = default_icon(&patch.icon);
        manifest.color = normalize_color(&patch.color)?;
        manifest.executable = executable;
        manifest.args = patch
            .args
            .iter()
            .map(|arg| arg.trim().to_string())
            .filter(|arg| !arg.is_empty())
            .collect();
        manifest.data_paths = data_paths;
        manifest.update_source = update_source;
        manifest.updated_at = now_rfc3339();
        write_json(&folder.join(".contained").join("app.json"), &manifest)?;
        if previous_version != manifest.version || previous_source != manifest.update_source {
            self.update_checks.retain(|check| check.app_id != app_id);
            self.save_checks()?;
        }
        Ok(self.app_view(manifest, &folder))
    }

    pub fn launch_app(&mut self, app_id: &str) -> Result<AppView> {
        let (mut manifest, folder) = self.load_manifest(app_id)?;
        let executable = normalize_rel_path(&manifest.executable).map_err(Error::msg)?;
        let abs_executable = folder.join(&executable);
        if !abs_executable.is_file() {
            return Err(Error::msg(format!(
                "Cannot launch {}: executable '{executable}' is missing",
                manifest.name
            )));
        }
        let mut command = Command::new(&abs_executable);
        command
            .args(&manifest.args)
            .current_dir(&folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(target_os = "linux")]
        for (name, value) in appimage_leftovers(std::env::vars_os().collect()) {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x00000008 | 0x00000200);
        }
        let child = command
            .spawn()
            .map_err(|err| Error::msg(format!("Could not launch {}: {err}", manifest.name)))?;
        self.is_running(app_id); // reaps finished processes
        self.children
            .entry(app_id.to_string())
            .or_default()
            .push(child);
        if self.settings.statistics {
            manifest.launch_count += 1;
            manifest.last_launched_at = Some(now_rfc3339());
            // The app runs already, also from a library that is read-only.
            let _ = write_json(&folder.join(".contained").join("app.json"), &manifest);
        }
        self.push_event(
            "launched",
            Some(app_id),
            &manifest.name,
            format!("Launched {}", manifest.name),
        );
        Ok(self.app_view(manifest, &folder))
    }

    pub fn set_hidden(&mut self, app_id: &str, hidden: bool) -> Result<AppView> {
        let (mut manifest, folder) = self.load_manifest(app_id)?;
        if manifest.hidden != hidden {
            manifest.hidden = hidden;
            write_json(&folder.join(".contained").join("app.json"), &manifest)?;
            self.push_event(
                if hidden { "hidden" } else { "unhidden" },
                Some(app_id),
                &manifest.name,
                if hidden {
                    format!("Hid {}", manifest.name)
                } else {
                    format!("Unhid {}", manifest.name)
                },
            );
        }
        Ok(self.app_view(manifest, &folder))
    }

    pub fn delete_app(&mut self, app_id: &str, external_paths: &[String]) -> Result<()> {
        let (manifest, folder) = self.load_manifest(app_id)?;
        self.ensure_closed(app_id, &manifest.name)?;
        let report = scan_storage(&manifest, &folder, &self.dirs);
        let allowed: Vec<_> = report
            .entries
            .iter()
            .filter(|entry| entry.kind == StorageKind::Outside && entry.deletable)
            .collect();
        let mut targets: Vec<PathBuf> = Vec::new();
        for requested in external_paths {
            let target = PathBuf::from(requested);
            let Some(entry) = allowed
                .iter()
                .find(|entry| Path::new(&entry.path) == target)
            else {
                return Err(Error::msg(format!(
                    "Refusing to delete untracked path: {requested}"
                )));
            };
            self.guard_external_path(Path::new(&entry.path))?;
            targets.push(PathBuf::from(&entry.path));
        }
        // Moving is all or nothing. Deleting in place could stop halfway, for example at a file
        // that is open on Windows, and leave a broken app.
        let trash = self.library_dir().join(STAGING).join(new_id());
        fs::create_dir_all(self.library_dir().join(STAGING))?;
        fs::rename(&folder, &trash)?;
        if let Err(err) = targets.iter().try_for_each(|target| remove_path(target)) {
            // Back in the library, so the user can try again.
            fs::rename(&trash, &folder)?;
            return Err(err);
        }
        // The next start removes what is left.
        let _ = remove_path(&trash);
        self.update_checks.retain(|check| check.app_id != app_id);
        let _ = self.save_checks();
        self.push_event(
            "deleted",
            None,
            &manifest.name,
            format!("Deleted {} from the library", manifest.name),
        );
        Ok(())
    }

    fn guard_external_path(&self, path: &Path) -> Result<()> {
        let forbidden = [
            self.dirs.home.clone(),
            self.dirs.config.clone(),
            self.dirs.data.clone(),
            self.dirs.data_local.clone(),
            self.dirs.cache.clone(),
            self.library_dir(),
            self.data_dir.clone(),
        ];
        // `starts_with` also protects every parent of these folders.
        if forbidden.iter().any(|f| f.starts_with(path)) {
            return Err(Error::msg("Refusing to delete a protected folder"));
        }
        Ok(())
    }

    pub fn delete_data(&mut self, app_id: &str, paths: &[String]) -> Result<()> {
        let (manifest, folder) = self.load_manifest(app_id)?;
        self.ensure_closed(app_id, &manifest.name)?;
        let report = scan_storage(&manifest, &folder, &self.dirs);
        let mut targets: Vec<(PathBuf, u64)> = Vec::new();
        for requested in paths {
            let target = PathBuf::from(requested);
            let Some(entry) = report.entries.iter().find(|entry| {
                entry.deletable && (Path::new(&entry.path) == target || entry.path == *requested)
            }) else {
                return Err(Error::msg(format!(
                    "Refusing to delete untracked data path: {requested}"
                )));
            };
            let target = PathBuf::from(&entry.path);
            match entry.kind {
                StorageKind::InFolder => {
                    let inside = target
                        .parent()
                        .is_some_and(|parent| stays_inside(&folder, parent));
                    if target == folder || !target.starts_with(&folder) || !inside {
                        return Err(Error::msg(
                            "Refusing to delete a path outside the app folder",
                        ));
                    }
                    let rest = target
                        .strip_prefix(&folder)
                        .unwrap_or(Path::new(""))
                        .to_string_lossy()
                        .replace('\\', "/");
                    if rest == ".contained" || rest.starts_with(".contained/") || rest.is_empty() {
                        return Err(Error::msg("Refusing to delete protected app files"));
                    }
                }
                StorageKind::Outside => self.guard_external_path(&target)?,
                _ => return Err(Error::msg("That path is not user data")),
            }
            targets.push((target, entry.bytes));
        }
        for (target, _) in &targets {
            remove_path(target)?;
        }
        if !targets.is_empty() {
            self.push_event(
                "dataCleared",
                Some(app_id),
                &manifest.name,
                format!(
                    "Cleared {} data location(s) for {}",
                    targets.len(),
                    manifest.name
                ),
            );
        }
        Ok(())
    }

    /// Apps with an update source, optionally limited to `ids`.
    pub fn update_targets(&self, ids: Option<&[String]>) -> Result<Vec<AppManifest>> {
        let (apps, _) = self.load_apps()?;
        Ok(apps
            .into_iter()
            .map(|(manifest, _)| manifest)
            .filter(|app| {
                app.update_source.is_some() && ids.is_none_or(|ids| ids.contains(&app.id))
            })
            .collect())
    }

    pub fn store_checks(&mut self, checks: Vec<UpdateCheck>) -> Result<()> {
        self.update_checks
            .retain(|old| !checks.iter().any(|new| new.app_id == old.app_id));
        self.update_checks.extend(checks);
        self.save_checks()
    }

    /// Source and installed version to hand to [`Fetcher::fetch`].
    pub fn update_request(&mut self, app_id: &str) -> Result<(UpdateSource, String)> {
        let (manifest, _) = self.load_manifest(app_id)?;
        self.ensure_closed(app_id, &manifest.name)?;
        let source = manifest
            .update_source
            .ok_or_else(|| Error::msg("This app has no update source configured"))?;
        Ok((source, manifest.version))
    }

    /// The library can change in Settings while a download runs.
    fn ensure_same_library(&self, staged: &Staged) -> Result<()> {
        if staged.content.starts_with(self.library_dir()) {
            Ok(())
        } else {
            Err(Error::msg(
                "The library folder changed during the download. Try again.",
            ))
        }
    }

    pub fn finish_update(&mut self, app_id: &str, staged: Staged) -> Result<AppView> {
        let (mut manifest, folder) = self.load_manifest(app_id)?;
        self.ensure_closed(app_id, &manifest.name)?;
        self.ensure_same_library(&staged)?;
        if !is_newer(&staged.release.latest_version, &manifest.version) {
            return Err(Error::msg(format!(
                "Already on the latest version (v{})",
                manifest.version
            )));
        }
        let content = &staged.content;
        let executable =
            updates::pick_executable(content, &manifest.name, Some(&manifest.executable))?;
        updates::record_shipped(content)?;
        updates::carry_over(&manifest, &folder, content)?;
        // The user can have picked a file of their own, like a start script, which came along.
        let executable = if updates::is_own_file(content, &manifest.executable) {
            manifest.executable.clone()
        } else {
            executable
        };
        make_executable(&content.join(&executable))?;
        let previous =
            std::mem::replace(&mut manifest.version, staged.release.latest_version.clone());
        manifest.executable = executable;
        manifest.updated_at = now_rfc3339();
        write_json(&content.join(".contained").join("app.json"), &manifest)?;
        updates::swap_folders(&folder, content, &self.library_dir())?;
        self.push_event(
            "updated",
            Some(app_id),
            &manifest.name,
            format!(
                "Updated {} from v{previous} to v{}",
                manifest.name, manifest.version
            ),
        );
        Ok(self.app_view(manifest, &folder))
    }

    /// Paths the UI may open in the file manager: the library and anything tracked for an app.
    pub fn openable(&self, path: &str) -> Result<()> {
        let tracked = Path::new(path) == self.library_dir()
            || self.load_apps()?.0.into_iter().any(|(manifest, folder)| {
                scan_storage(&manifest, &folder, &self.dirs)
                    .entries
                    .iter()
                    .any(|entry| entry.path == path)
            });
        if tracked {
            Ok(())
        } else {
            Err(Error::msg("That folder is not managed by Contained"))
        }
    }

    pub fn update_settings(&mut self, patch: SettingsPatch) -> Result<Settings> {
        if let Some(raw_library) = patch.library_dir {
            let trimmed = raw_library.trim();
            if trimmed.is_empty() {
                return Err(Error::msg("Library folder cannot be empty"));
            }
            let expanded = expand_tilde(trimmed, &self.dirs.home);
            if !expanded.is_absolute() {
                return Err(Error::msg(
                    "Library folder must be an absolute path or start with ~/",
                ));
            }
            fs::create_dir_all(&expanded)?;
            if expanded != self.library_dir() {
                // Not for the current library, where it would remove a running download.
                updates::recover(&expanded)?;
                if !self.settings.setup_done {
                    // Only removes the default folder while it is still empty.
                    let _ = fs::remove_dir(self.library_dir());
                }
            }
            self.settings.library_dir = expanded.to_string_lossy().to_string();
        }
        if let Some(theme) = patch.theme {
            self.settings.theme = simple_id(&theme)?;
        }
        if let Some(accent) = patch.accent {
            let trimmed = accent.trim();
            if trimmed.is_empty() {
                self.settings.accent = None;
            } else {
                self.settings.accent = Some(normalize_color(trimmed)?);
            }
        }
        if let Some(auto) = patch.auto_check_updates {
            self.settings.auto_check_updates = auto;
        }
        if let Some(language) = patch.language {
            self.settings.language = match language.trim() {
                "" => None,
                language => Some(simple_id(language)?),
            };
        }
        if let Some(grid) = patch.grid {
            self.settings.grid = grid;
        }
        if let Some(statistics) = patch.statistics {
            self.settings.statistics = statistics;
        }
        if let Some(done) = patch.setup_done {
            self.settings.setup_done = done;
        }
        self.save_settings()?;
        Ok(self.settings.clone())
    }

    /// A missing library reads as an empty one, which must not pass for the user's apps.
    fn ensure_library(&self) -> Result<()> {
        if self.library_dir().is_dir() {
            Ok(())
        } else {
            Err(Error::msg(
                "The library folder is not available. Connect its drive or choose another folder first.",
            ))
        }
    }

    /// Forgets activity, launch counts and last launches.
    pub fn clear_history(&mut self) -> Result<()> {
        self.ensure_library()?;
        for (mut manifest, folder) in self.load_apps()?.0 {
            if manifest.launch_count > 0 || manifest.last_launched_at.is_some() {
                manifest.launch_count = 0;
                manifest.last_launched_at = None;
                write_json(&folder.join(".contained").join("app.json"), &manifest)?;
            }
        }
        self.events.clear();
        self.save_events()
    }

    pub fn export(&self, path: &Path) -> Result<()> {
        self.ensure_library()?;
        write_json(
            path,
            &Backup {
                app: "Contained".into(),
                format_version: BACKUP_VERSION,
                exported_at: now_rfc3339(),
                settings: self.settings.clone(),
                apps: self
                    .load_apps()?
                    .0
                    .into_iter()
                    .map(|(app, _)| app)
                    .collect(),
                events: self.events.clone(),
            },
        )
    }

    /// Restores app details and history. `replace` also takes over the settings and drops
    /// the current history. The library folder and installed files stay as they are.
    pub fn import(&mut self, path: &Path, replace: bool) -> Result<ImportReport> {
        let backup = read_backup(path)?;
        self.ensure_library()?;
        let library = self.library_dir();
        let (installed, _) = self.load_apps()?;
        let mut writes: Vec<(PathBuf, AppManifest)> = Vec::new();
        let mut missing = Vec::new();
        let mut other_source = Vec::new();
        // Apps the backup does not know by id. A saved app may claim one of them by name.
        let mut unclaimed: Vec<&InstalledApp> = installed
            .iter()
            .filter(|(app, _)| !backup.apps.iter().any(|saved| saved.id == app.id))
            .collect();
        for saved in backup.apps {
            let by_id = installed.iter().find(|(app, _)| app.id == saved.id);
            let current = by_id.or_else(|| {
                let named = |app: &&InstalledApp| app.0.name == saved.name;
                let index = unclaimed.iter().position(named)?;
                let only = unclaimed.iter().filter(|app| named(app)).count() == 1;
                only.then(|| unclaimed.remove(index))
            });
            if let Some((app, folder)) = current {
                if app.update_source != saved.update_source {
                    other_source.push(app.id.clone());
                }
                let merged = AppManifest {
                    // These describe the files on disk, which a backup does not change.
                    id: app.id.clone(),
                    version: app.version.clone(),
                    executable: app.executable.clone(),
                    updated_at: app.updated_at.clone(),
                    launch_count: if replace {
                        saved.launch_count
                    } else {
                        saved.launch_count.max(app.launch_count)
                    },
                    last_launched_at: if replace {
                        saved.last_launched_at.clone()
                    } else {
                        saved
                            .last_launched_at
                            .clone()
                            .max(app.last_launched_at.clone())
                    },
                    ..saved
                };
                writes.push((folder.clone(), merged));
            } else if library.join(&saved.id).join(&saved.executable).is_file() {
                writes.push((library.join(&saved.id), saved));
            } else {
                missing.push(MissingApp {
                    id: saved.id,
                    name: saved.name,
                    update_source: saved.update_source,
                });
            }
        }

        let restored = writes.len();
        if replace {
            // The history from the file knows nothing about these.
            writes.extend(unclaimed.into_iter().map(|(app, folder)| {
                let app = AppManifest {
                    launch_count: 0,
                    last_launched_at: None,
                    ..app.clone()
                };
                (folder.clone(), app)
            }));
        }

        let settings = if replace {
            Settings {
                library_dir: self.settings.library_dir.clone(),
                setup_done: true,
                ..backup.settings
            }
        } else {
            self.settings.clone()
        };
        let mut events = if replace {
            Vec::new()
        } else {
            self.events.clone()
        };
        for event in backup.events {
            if !events.iter().any(|known| known.id == event.id) {
                events.push(event);
            }
        }
        events.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
        events.truncate(MAX_EVENTS);

        let mut files = Vec::new();
        for (folder, app) in &writes {
            let file = folder.join(".contained").join("app.json");
            files.push((file, serde_json::to_vec_pretty(app)?));
        }
        files.push((self.settings_path(), serde_json::to_vec_pretty(&settings)?));
        files.push((self.events_path(), serde_json::to_vec_pretty(&events)?));
        write_together(files)?;
        self.settings = settings;
        self.events = events;
        self.update_checks
            .retain(|check| !other_source.contains(&check.app_id));
        let _ = self.save_checks();
        Ok(ImportReport { restored, missing })
    }

    /// Returns to the first start. Apps and their data stay in the library folder.
    pub fn reset(&mut self) -> Result<()> {
        self.clear_history()?;
        for name in [
            "settings.json",
            "events.json",
            "update_checks.json",
            SELF_UPDATE,
            CHANGELOG,
        ] {
            remove_path(&self.data_dir.join(name))?;
        }
        *self = Self::open(self.data_dir.clone(), self.dirs.clone())?;
        Ok(())
    }

    /// The last check for a new Contained, if it is less than a day old.
    pub fn recent_self_check(&self) -> Option<UpdateCheck> {
        let check: UpdateCheck = read_json(&self.data_dir.join(SELF_UPDATE)).ok()??;
        let checked = OffsetDateTime::parse(&check.checked_at, &Rfc3339).ok()?;
        (OffsetDateTime::now_utc() - checked < Duration::days(1)).then_some(check)
    }

    pub fn store_self_check(&self, check: &UpdateCheck) -> Result<()> {
        write_json(&self.data_dir.join(SELF_UPDATE), check)
    }

    /// Release notes from the last time they could be loaded.
    pub fn cached_changelog(&self) -> Vec<ReleaseNotes> {
        read_json_or_default(&self.data_dir.join(CHANGELOG)).unwrap_or_default()
    }

    pub fn store_changelog(&self, releases: &[ReleaseNotes]) -> Result<()> {
        write_json(&self.data_dir.join(CHANGELOG), &releases)
    }
}

/// The AppImage of Contained runs with its own libraries, theme and window system. Other apps
/// break with those, so this lists what to change (or remove) for them. Empty in other builds.
#[cfg(target_os = "linux")]
fn appimage_leftovers(vars: Vec<(OsString, OsString)>) -> Vec<(OsString, Option<OsString>)> {
    let Some(mount) = vars.iter().find(|(name, _)| name == "APPDIR") else {
        return Vec::new();
    };
    let mount = PathBuf::from(&mount.1);
    let set_by_appimage = [
        "APPDIR",
        "APPIMAGE",
        "ARGV0",
        "OWD",
        "GDK_BACKEND",
        "GTK_THEME",
    ];
    let mut changes = Vec::new();
    for (name, value) in vars {
        let (inside, others): (Vec<_>, Vec<_>) =
            std::env::split_paths(&value).partition(|path| path.starts_with(&mount));
        if set_by_appimage.iter().any(|own| name == *own) {
            changes.push((name, None));
        } else if !inside.is_empty() {
            // An empty entry in a search path means the current folder.
            let others = others.into_iter().filter(|path| path != Path::new(""));
            let rest = std::env::join_paths(others).unwrap_or_default();
            changes.push((name, Some(rest).filter(|rest| !rest.is_empty())));
        }
    }
    changes
}

/// The executable gets its permissions changed, so it must not be a link to someone else's file.
fn write_details(folder: &Path, manifest: &AppManifest) -> Result<()> {
    make_executable(&folder.join(&manifest.executable))?;
    write_json(&folder.join(".contained").join("app.json"), manifest)
}

/// All or nothing: undoes earlier writes when a later one fails.
fn write_together(files: Vec<(PathBuf, Vec<u8>)>) -> Result<()> {
    let mut undo: Vec<(PathBuf, Option<Vec<u8>>)> = Vec::new();
    for (file, bytes) in files {
        let before = match fs::read(&file) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            other => other.map(Some),
        };
        let written = before
            .map_err(Error::from)
            .and_then(|before| atomic_write(&file, &bytes).map(|()| before));
        match written {
            Ok(before) => undo.push((file, before)),
            Err(err) => {
                // Newest first: a backup can name the same app twice.
                for (file, before) in undo.into_iter().rev() {
                    let _ = match before {
                        Some(bytes) => atomic_write(&file, &bytes),
                        None => remove_path(&file),
                    };
                }
                return Err(err);
            }
        }
    }
    Ok(())
}

fn ensure_own_executable(folder: &Path, manifest: &AppManifest) -> Result<()> {
    if stays_inside(folder, &folder.join(&manifest.executable)) {
        Ok(())
    } else {
        Err(Error::msg(
            "The executable is a link to a file outside the app folder",
        ))
    }
}

/// One app from a backup, to install it again.
pub fn saved_app(path: &Path, id: &str) -> Result<(AppManifest, UpdateSource)> {
    let app = read_backup(path)?
        .apps
        .into_iter()
        .find(|app| app.id == id)
        .ok_or_else(|| Error::AppNotFound(id.to_string()))?;
    let source = app
        .update_source
        .clone()
        .ok_or_else(|| Error::msg("This app has no update source configured"))?;
    Ok((app, source))
}

/// Reads a backup as untrusted input: every field is checked before anything changes.
fn read_backup(path: &Path) -> Result<Backup> {
    let invalid = || Error::msg("This file is not a Contained backup");
    if fs::metadata(path)?.len() > 10 * 1024 * 1024 {
        return Err(invalid());
    }
    let raw: serde_json::Value = serde_json::from_slice(&fs::read(path)?).map_err(|_| invalid())?;
    if raw["app"] != "Contained" {
        return Err(invalid());
    }
    if raw["formatVersion"].as_u64().unwrap_or(0) > u64::from(BACKUP_VERSION) {
        return Err(Error::msg(
            "This backup comes from a newer version of Contained. Update Contained first.",
        ));
    }
    let mut backup: Backup = serde_json::from_value(raw).map_err(|_| invalid())?;
    for app in &mut backup.apps {
        validate_app_id(&app.id)?;
        app.executable = normalize_rel_path(&app.executable).map_err(Error::msg)?;
        app.data_paths = normalize_data_paths(&app.data_paths).map_err(Error::msg)?;
        app.color = normalize_color(&app.color)?;
        app.icon = default_icon(&app.icon);
        app.update_source = app
            .update_source
            .take()
            .map(normalize_update_source)
            .transpose()?;
    }
    backup.settings.theme = simple_id(&backup.settings.theme)?;
    backup.settings.accent = backup
        .settings
        .accent
        .as_deref()
        .map(normalize_color)
        .transpose()?;
    backup.settings.language = backup
        .settings
        .language
        .as_deref()
        .map(simple_id)
        .transpose()?;
    Ok(backup)
}

fn simple_id(raw: &str) -> Result<String> {
    let id = raw.trim();
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(Error::msg(format!("Invalid setting '{id}'")));
    }
    Ok(id.to_string())
}

fn default_category(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "Other".to_string()
    } else {
        trimmed.to_string()
    }
}

fn default_icon(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "box".to_string()
    } else {
        trimmed.chars().take(8).collect()
    }
}

/// Gives installed apps distinct, stable icon colors.
fn color_for(name: &str) -> String {
    const COLORS: [&str; 7] = [
        "#5e6ad2", "#0f8a6d", "#d9730d", "#0891d1", "#b0457b", "#3f9142", "#8a6f4d",
    ];
    let sum: usize = name.bytes().map(usize::from).sum();
    COLORS[sum % COLORS.len()].to_string()
}

fn normalize_color(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or("");
    if (hex.len() == 3 || hex.len() == 6) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(format!("#{}", hex.to_lowercase()))
    } else {
        Err(Error::msg("Color must be a hex value like #5865f2"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use crate::model::{DataCandidate, StorageReport, UpdateProgress, UpdateStage};
    use tempfile::TempDir;

    fn test_dirs(root: &Path) -> PlatformDirs {
        PlatformDirs {
            home: root.join("home"),
            config: root.join("home/.config"),
            data: root.join("home/.local/share"),
            data_local: root.join("home/.local/share"),
            cache: root.join("home/.cache"),
        }
    }

    fn make_manager(root: &Path) -> Manager {
        let dirs = test_dirs(root);
        fs::create_dir_all(&dirs.home).unwrap();
        Manager::open(root.join("data"), dirs).unwrap()
    }

    fn make_portable_app(root: &Path, name: &str, version: &str) -> PathBuf {
        let source = root.join("downloads").join(name);
        fs::create_dir_all(source.join("data")).unwrap();
        fs::create_dir_all(source.join("bin")).unwrap();
        fs::write(source.join("bin").join("app"), b"#!/bin/sh\necho hi\n").unwrap();
        fs::write(source.join("data").join("notes.txt"), b"user notes").unwrap();
        fs::write(source.join("readme.txt"), format!("{name} {version}")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                source.join("bin").join("app"),
                fs::Permissions::from_mode(0o755),
            )
            .unwrap();
        }
        source
    }

    fn add_sample(manager: &mut Manager, root: &Path, name: &str) -> AppView {
        let source = make_portable_app(root, name, "1.0.0");
        manager
            .add_app(AddAppInput {
                source_dir: source.to_string_lossy().to_string(),
                executable: "bin/app".into(),
                name: name.to_string(),
                description: "Test app".into(),
                version: "1.0.0".into(),
                category: "Utilities".into(),
                icon: "T".into(),
                color: "#5865F2".into(),
                data_paths: vec!["data".into()],
                update_source: None,
                args: vec![],
            })
            .unwrap()
    }

    fn storage(manager: &Manager, id: &str) -> StorageReport {
        let (manifest, folder) = manager.load_manifest(id).unwrap();
        manager.app_view(manifest, &folder).storage
    }

    fn check_all(manager: &mut Manager) -> Vec<UpdateCheck> {
        let checks = manager
            .fetcher()
            .check(&manager.update_targets(None).unwrap());
        manager.store_checks(checks.clone()).unwrap();
        checks
    }

    fn install(
        manager: &mut Manager,
        id: &str,
        progress: &mut dyn FnMut(UpdateProgress),
    ) -> Result<AppView> {
        let (source, version) = manager.update_request(id)?;
        let staged = manager
            .fetcher()
            .fetch(id, Some(&version), &source, progress)?;
        manager.finish_update(id, staged)
    }

    #[cfg(unix)]
    fn wait_closed(manager: &mut Manager, id: &str) {
        for _ in 0..200 {
            if !manager.is_running(id) {
                return;
            }
            thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("{id} never exited");
    }

    // The fixture is a shell script, which Windows cannot start.
    #[cfg(unix)]
    #[test]
    fn add_launch_hide_and_delete_roundtrip() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let app = add_sample(&mut manager, tmp.path(), "Demo Tool");
        assert_eq!(app.manifest.id, "demo-tool");
        assert!(app.executable_exists);
        assert_eq!(app.storage.in_folder_bytes, 10);
        assert!(app.folder_path.ends_with("demo-tool"));

        let boot = manager.bootstrap().unwrap();
        assert_eq!(boot.library.app_count, 1);
        assert_eq!(boot.library.updates_available, 0);
        assert_eq!(boot.events[0].kind, "installed");

        // Launching updates counters and activity.
        let launched = manager.launch_app("demo-tool").unwrap();
        assert_eq!(launched.manifest.launch_count, 1);
        assert!(launched.manifest.last_launched_at.is_some());
        assert_eq!(manager.bootstrap().unwrap().events[0].kind, "launched");

        // Hiding persists.
        let hidden = manager.set_hidden("demo-tool", true).unwrap();
        assert!(hidden.manifest.hidden);
        assert_eq!(manager.bootstrap().unwrap().library.hidden_count, 1);

        // Editing keeps the id but updates metadata.
        let edited = manager
            .update_app(
                "demo-tool",
                UpdateAppInput {
                    name: "Demo Tool Pro".into(),
                    description: "Better".into(),
                    version: "1.0.1".into(),
                    category: "Developer".into(),
                    icon: "D".into(),
                    color: "#112233".into(),
                    executable: "bin/app".into(),
                    args: vec!["--portable".into()],
                    data_paths: vec!["data".into(), "bin/nested".into()],
                    update_source: None,
                },
            )
            .unwrap();
        assert_eq!(edited.manifest.name, "Demo Tool Pro");
        assert_eq!(edited.manifest.id, "demo-tool");
        assert_eq!(edited.manifest.version, "1.0.1");

        // A second app with the same name gets a unique id.
        let second = add_sample(&mut manager, tmp.path(), "Demo Tool Pro");
        assert_eq!(second.manifest.id, "demo-tool-pro");

        wait_closed(&mut manager, "demo-tool");
        manager.delete_app("demo-tool", &[]).unwrap();
        let boot = manager.bootstrap().unwrap();
        assert_eq!(boot.library.app_count, 1);
        assert!(!Path::new(&app.folder_path).exists());
        assert_eq!(boot.events[0].kind, "deleted");
    }

    #[test]
    fn rejects_unsafe_add_inputs() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let source = make_portable_app(tmp.path(), "Unsafe", "1.0.0");
        let base = AddAppInput {
            source_dir: source.to_string_lossy().to_string(),
            executable: "../escape".into(),
            name: "Unsafe".into(),
            description: String::new(),
            version: "1.0.0".into(),
            category: String::new(),
            icon: "U".into(),
            color: "#123456".into(),
            data_paths: vec!["data".into()],
            update_source: None,
            args: vec![],
        };
        assert!(manager.add_app(base.clone()).is_err());

        let mut bad_data = base.clone();
        bad_data.executable = "bin/app".into();
        bad_data.data_paths = vec!["../outside".into()];
        assert!(manager.add_app(bad_data).is_err());

        let mut bad_source = base.clone();
        bad_source.executable = "bin/app".into();
        bad_source.source_dir = manager.library_dir().to_string_lossy().to_string();
        assert!(manager.add_app(bad_source).is_err());

        assert_eq!(manager.bootstrap().unwrap().library.app_count, 0);
    }

    #[test]
    fn scans_and_clears_in_folder_and_outside_data() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let app = add_sample(&mut manager, tmp.path(), "Tracker");
        // Simulate data written outside the portable folder.
        let outside = tmp.path().join("home/.config/tracker");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("settings.ini"), vec![b'x'; 64]).unwrap();
        let cache = tmp.path().join("home/.cache/tracker");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("blob.bin"), vec![b'y'; 100]).unwrap();

        let report = storage(&manager, "tracker");
        assert_eq!(report.outside_bytes, 164);
        assert!(report.watched.iter().any(|p| p == "~/.config/tracker"));
        let config_entry = report
            .entries
            .iter()
            .find(|e| e.kind == StorageKind::Outside && e.display_path == "~/.config/tracker")
            .unwrap();
        assert!(config_entry.deletable);

        // Untracked paths are refused.
        let err = manager
            .delete_data(
                "tracker",
                &[tmp
                    .path()
                    .join("home/.config")
                    .to_string_lossy()
                    .to_string()],
            )
            .unwrap_err();
        assert!(err.to_string().contains("Refusing"));

        let data_entry = report
            .entries
            .iter()
            .find(|e| e.kind == StorageKind::InFolder)
            .unwrap();
        manager
            .delete_data(
                "tracker",
                &[data_entry.path.clone(), config_entry.path.clone()],
            )
            .unwrap();
        let after = storage(&manager, "tracker");
        assert_eq!(after.in_folder_bytes, 0);
        assert_eq!(after.outside_bytes, 100);
        assert!(!outside.exists());
        assert!(!Path::new(&data_entry.path).exists());
        assert!(cache.exists());
        assert_eq!(manager.bootstrap().unwrap().events[0].kind, "dataCleared");

        // Deleting the app removes remaining tracked external data when requested.
        let cache_path = cache.to_string_lossy().to_string();
        manager.delete_app("tracker", &[cache_path]).unwrap();
        assert!(!cache.exists());
        assert!(!Path::new(&app.folder_path).exists());
    }

    #[test]
    fn manifest_update_checks_downloads_verifies_and_preserves_data() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let app = add_sample(&mut manager, tmp.path(), "Updatable");
        // User data inside the portable folder must survive an update.
        let data_file = Path::new(&app.folder_path).join("data/notes.txt");
        assert_eq!(fs::read(&data_file).unwrap(), b"user notes");

        // Build a zip update containing a renamed executable and bundled defaults.
        let zip_path = tmp.path().join("release-2.0.0.zip");
        {
            let file = fs::File::create(&zip_path).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .unix_permissions(0o755);
            zip.start_file("Updatable-2.0.0/bin/app", options).unwrap();
            zip.write_all(b"#!/bin/sh\necho v2\n").unwrap();
            zip.start_file("Updatable-2.0.0/data/notes.txt", options)
                .unwrap();
            zip.write_all(b"bundled default should be replaced")
                .unwrap();
            zip.start_file("Updatable-2.0.0/CHANGELOG.txt", options)
                .unwrap();
            zip.write_all(b"2.0.0").unwrap();
            zip.finish().unwrap();
        }
        let zip_bytes = fs::read(&zip_path).unwrap();
        let digest = {
            use sha2::{Digest, Sha256};
            let mut hasher = Sha256::new();
            hasher.update(&zip_bytes);
            hasher
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        };

        // The manifest/zip server serves both files from one tiny listener.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let manifest_body = format!(
            "{{\"version\":\"2.0.0\",\"url\":\"http://{addr}/Updatable-2.0.0.zip\",\"sha256\":\"{digest}\",\"notes\":\"Big update\"}}"
        );
        let manifest_for_server = manifest_body.clone();
        let zip_for_server = zip_bytes.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let (status, body): (&str, &[u8]) = if request.contains("Updatable-2.0.0.zip") {
                    ("200 OK", &zip_for_server)
                } else if request.contains("/manifest.json") {
                    ("200 OK", manifest_for_server.as_bytes())
                } else {
                    ("404 Not Found", b"not found")
                };
                let header = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        });

        let source = UpdateSource::Manifest {
            url: format!("http://{addr}/manifest.json"),
        };
        let updated = manager
            .update_app(
                "updatable",
                UpdateAppInput {
                    name: app.manifest.name.clone(),
                    description: app.manifest.description.clone(),
                    version: app.manifest.version.clone(),
                    category: app.manifest.category.clone(),
                    icon: app.manifest.icon.clone(),
                    color: app.manifest.color.clone(),
                    executable: app.manifest.executable.clone(),
                    args: vec![],
                    data_paths: app.manifest.data_paths.clone(),
                    update_source: Some(source),
                },
            )
            .unwrap();
        assert!(updated.update.is_none());

        let checks = check_all(&mut manager);
        assert_eq!(checks.len(), 1);
        assert!(checks[0].available);
        assert_eq!(checks[0].latest_version.as_deref(), Some("2.0.0"));
        assert_eq!(checks[0].notes.as_deref(), Some("Big update"));
        let boot = manager.bootstrap().unwrap();
        assert_eq!(boot.library.updates_available, 1);

        // A file the app wrote next to its executable, outside any configured data path.
        fs::write(
            Path::new(&app.folder_path).join("session.xml"),
            b"open tabs",
        )
        .unwrap();
        let mut stages: Vec<UpdateStage> = Vec::new();
        let updated = install(&mut manager, "updatable", &mut |progress| {
            stages.push(progress.stage)
        })
        .unwrap();
        assert_eq!(updated.manifest.version, "2.0.0");
        assert_eq!(updated.manifest.id, "updatable");
        assert!(stages.contains(&UpdateStage::Downloading));
        assert!(stages.contains(&UpdateStage::Verifying));
        // Executable was found in the versioned top-level folder.
        assert_eq!(updated.manifest.executable, "bin/app");
        assert!(updated.executable_exists);
        // User data survived, new files arrived, metadata stayed.
        let folder = Path::new(&updated.folder_path);
        assert_eq!(
            fs::read(folder.join("data/notes.txt")).unwrap(),
            b"user notes"
        );
        assert_eq!(fs::read(folder.join("session.xml")).unwrap(), b"open tabs");
        assert_eq!(fs::read(folder.join("CHANGELOG.txt")).unwrap(), b"2.0.0");
        assert!(folder.join(".contained/app.json").is_file());
        // Staging is cleaned up and backups are gone.
        let library = manager.library_dir();
        let leftovers: Vec<_> = fs::read_dir(&library)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|name| {
                name.starts_with(".contained-backup") || name.starts_with(".contained-staging")
            })
            .collect();
        // .contained-staging itself may remain, but must be empty.
        for name in leftovers {
            let path = library.join(&name);
            if path.is_dir() {
                assert_eq!(
                    fs::read_dir(&path).unwrap().count(),
                    0,
                    "leftover in {name}"
                );
            }
        }
        // Cache now reflects the installed version, and activity was recorded.
        let boot = manager.bootstrap().unwrap();
        assert_eq!(boot.library.updates_available, 0);
        assert_eq!(boot.apps[0].manifest.version, "2.0.0");
        assert_eq!(boot.events[0].kind, "updated");
        assert!(boot.events[0].message.contains("1.0.0"));
    }

    #[test]
    fn rejects_checksum_mismatch_and_keeps_existing_install() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let app = add_sample(&mut manager, tmp.path(), "Guarded");
        let before = fs::read(Path::new(&app.folder_path).join("readme.txt")).unwrap();

        let good_zip = tmp.path().join("good.zip");
        {
            let file = fs::File::create(&good_zip).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            zip.start_file("bin/app", options).unwrap();
            zip.write_all(b"#!/bin/sh\necho bad\n").unwrap();
            zip.finish().unwrap();
        }
        let zip_bytes = fs::read(&good_zip).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let manifest_body = format!(
            "{{\"version\":\"9.9.9\",\"url\":\"http://{addr}/good.zip\",\"sha256\":\"{}\"}}",
            "0".repeat(64)
        );
        thread::spawn(move || {
            for stream in listener.incoming().take(8) {
                let Ok(mut stream) = stream else { break };
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let body: &[u8] = if request.contains("good.zip") {
                    &zip_bytes
                } else {
                    manifest_body.as_bytes()
                };
                let header = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        });
        manager
            .update_app(
                "guarded",
                UpdateAppInput {
                    name: app.manifest.name.clone(),
                    description: app.manifest.description.clone(),
                    version: app.manifest.version.clone(),
                    category: app.manifest.category.clone(),
                    icon: app.manifest.icon.clone(),
                    color: app.manifest.color.clone(),
                    executable: app.manifest.executable.clone(),
                    args: vec![],
                    data_paths: app.manifest.data_paths.clone(),
                    update_source: Some(UpdateSource::Manifest {
                        url: format!("http://{addr}/manifest.json"),
                    }),
                },
            )
            .unwrap();
        let err = install(&mut manager, "guarded", &mut |_| {}).unwrap_err();
        assert!(err.to_string().contains("Checksum mismatch"), "{err}");
        let boot = manager.bootstrap().unwrap();
        assert_eq!(boot.apps[0].manifest.version, "1.0.0");
        assert_eq!(
            fs::read(Path::new(&boot.apps[0].folder_path).join("readme.txt")).unwrap(),
            before
        );
    }

    #[test]
    fn settings_manage_library_and_appearance() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let original = manager.settings().library_dir.clone();
        let new_library = tmp.path().join("home/Elsewhere");
        let updated = manager
            .update_settings(SettingsPatch {
                library_dir: Some(new_library.to_string_lossy().to_string()),
                theme: Some("nord".into()),
                accent: Some("#ff00aa".into()),
                auto_check_updates: Some(false),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(updated.theme, "nord");
        assert_eq!(updated.accent.as_deref(), Some("#ff00aa"));
        assert!(!updated.auto_check_updates);
        assert_ne!(updated.library_dir, original);
        assert!(new_library.exists());
        assert!(manager
            .update_settings(SettingsPatch {
                accent: Some("not-a-color".into()),
                ..Default::default()
            })
            .is_err());
        let reset = manager
            .update_settings(SettingsPatch {
                accent: Some(String::new()),
                ..Default::default()
            })
            .unwrap();
        assert!(reset.accent.is_none());
        // Persisted across reopen.
        let reopened = Manager::open(tmp.path().join("data"), test_dirs(tmp.path())).unwrap();
        assert_eq!(reopened.settings().theme, "nord");
        assert!(!reopened.settings().auto_check_updates);
    }

    #[test]
    fn inspect_source_detects_executables_and_data() {
        let tmp = TempDir::new().unwrap();
        let manager = make_manager(tmp.path());
        let source = tmp.path().join("downloads/Notes-3.2.1");
        fs::create_dir_all(source.join("data")).unwrap();
        fs::create_dir_all(source.join("extras")).unwrap();
        fs::write(source.join("Notes.sh"), b"#!/bin/sh\n").unwrap();
        fs::write(source.join("extras/helper.sh"), b"echo helper").unwrap();
        fs::write(source.join("data/db.sqlite"), vec![0u8; 12]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(source.join("Notes.sh"), fs::Permissions::from_mode(0o755))
                .unwrap();
        }
        let inspection = manager.inspect_source(&source.to_string_lossy()).unwrap();
        assert_eq!(inspection.name, "Notes");
        assert_eq!(inspection.version, "3.2.1");
        assert!(!inspection.already_managed);
        assert!(inspection.executables.iter().any(|e| e.path == "Notes.sh"));
        assert!(inspection
            .in_folder_data
            .iter()
            .any(|d: &DataCandidate| d.path == "data" && d.exists && d.bytes == 12));
        assert!(inspection
            .external_data
            .iter()
            .any(|e| e.display_path == "~/.config/notes"));
    }

    #[test]
    fn missing_manifest_returns_error_check() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let app = add_sample(&mut manager, tmp.path(), "Offline");
        // Localhost port with nothing listening.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        manager
            .update_app(
                "offline",
                UpdateAppInput {
                    name: app.manifest.name.clone(),
                    description: app.manifest.description.clone(),
                    version: app.manifest.version.clone(),
                    category: app.manifest.category.clone(),
                    icon: app.manifest.icon.clone(),
                    color: app.manifest.color.clone(),
                    executable: app.manifest.executable.clone(),
                    args: vec![],
                    data_paths: app.manifest.data_paths.clone(),
                    update_source: Some(UpdateSource::Manifest {
                        url: format!("http://{addr}/manifest.json"),
                    }),
                },
            )
            .unwrap();
        let checks = check_all(&mut manager);
        assert_eq!(checks.len(), 1);
        assert!(!checks[0].available);
        assert!(checks[0].error.is_some());
        let boot = manager.bootstrap().unwrap();
        assert_eq!(boot.library.updates_available, 0);
        assert!(boot.apps[0].update.as_ref().unwrap().error.is_some());
    }

    #[test]
    fn installs_new_app_and_drops_only_shipped_files_on_update() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let first = staged(
            &manager,
            "1.0",
            &[("tool.sh", "1"), ("old.so", "1"), ("sub/a.txt", "1")],
        );
        let second = staged(
            &manager,
            "2.0",
            &[("tool.sh", "2"), ("new.so", "2"), ("prefs.ini", "default")],
        );
        let third = staged(
            &manager,
            "3.0",
            &[("tool.sh", "3"), ("prefs.ini", "default")],
        );

        let app = manager
            .finish_install("Tool", manifest_source(), None, first)
            .unwrap();
        assert_eq!(
            (app.manifest.id.as_str(), app.manifest.executable.as_str()),
            ("tool", "tool.sh")
        );
        let folder = PathBuf::from(&app.folder_path);
        fs::write(folder.join("prefs.ini"), "mine").unwrap();

        let app = manager.finish_update("tool", second).unwrap();
        assert_eq!(app.manifest.version, "2.0");
        assert_eq!(fs::read(folder.join("tool.sh")).unwrap(), b"2");
        assert_eq!(fs::read(folder.join("prefs.ini")).unwrap(), b"mine");
        assert!(!folder.join("old.so").exists() && !folder.join("sub").exists());
        assert!(folder.join("new.so").exists());

        // The file stays the user's, although 2.0 shipped one with that name.
        manager.finish_update("tool", third).unwrap();
        assert_eq!(fs::read(folder.join("prefs.ini")).unwrap(), b"mine");
        assert!(!folder.join("new.so").exists());
    }

    #[test]
    fn a_manifest_cannot_point_data_outside_its_folder() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let app = add_sample(&mut manager, tmp.path(), "Copied");
        let folder = PathBuf::from(&app.folder_path);
        let precious = tmp.path().join("precious");
        fs::create_dir_all(&precious).unwrap();
        let path = folder.join(".contained/app.json");
        let mut manifest: AppManifest = read_json(&path).unwrap().unwrap();

        manifest.data_paths = vec!["../../precious".into()];
        write_json(&path, &manifest).unwrap();
        assert!(manager.bootstrap().unwrap().apps.is_empty());
        assert!(manager.delete_app(&app.manifest.id, &[]).is_err());

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(tmp.path(), folder.join("link")).unwrap();
            manifest.data_paths = vec!["link/precious".into()];
            write_json(&path, &manifest).unwrap();
            let target = folder.join("link/precious").to_string_lossy().to_string();
            let err = manager.delete_data(&app.manifest.id, &[target]);
            assert!(err.unwrap_err().to_string().contains("outside"));
        }
        assert!(precious.is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn a_release_cannot_write_through_links() {
        let tmp = TempDir::new().unwrap();
        let other = tmp.path().join("other");
        fs::create_dir_all(&other).unwrap();
        let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
        for dir in [&old, &new] {
            fs::create_dir_all(dir).unwrap();
        }
        std::os::unix::fs::symlink(&other, new.join(".contained")).unwrap();
        updates::record_shipped(&new).unwrap();
        assert!(!other.join("files.json").exists() && new.join(".contained/files.json").is_file());

        fs::create_dir_all(old.join("data")).unwrap();
        fs::write(old.join("data/save.db"), "mine").unwrap();
        std::os::unix::fs::symlink(&other, new.join("data")).unwrap();
        let mut manager = make_manager(&tmp.path().join("m"));
        let mut manifest = add_sample(&mut manager, tmp.path(), "Linked").manifest;
        manifest.data_paths = vec!["data/save.db".into()];
        assert!(updates::carry_over(&manifest, &old, &new).is_err());
        assert!(!other.join("save.db").exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn knows_an_app_runs_after_a_restart_or_when_its_script_ends() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let app = add_sample(&mut manager, tmp.path(), "Runner");
        let id = app.manifest.id.clone();
        let script = Path::new(&app.folder_path).join(&app.manifest.executable);
        let run = |manager: &mut Manager, body: &str| {
            fs::write(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
            manager.launch_app(&id).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(150));
        };

        run(&mut manager, "sleep 1 & exit 0");
        assert!(manager.is_running(&id));
        std::thread::sleep(std::time::Duration::from_millis(1200));
        assert!(!manager.is_running(&id));

        // Started by hand, with an interpreter option and a relative path.
        fs::write(&script, "sleep 1; true\n").unwrap();
        let name = script.file_name().unwrap();
        let mut by_hand = Command::new("/bin/sh")
            .arg("-e")
            .arg(name)
            .current_dir(script.parent().unwrap())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(150));
        assert!(manager.is_running(&id));
        by_hand.wait().unwrap();
        assert!(!manager.is_running(&id));

        run(&mut manager, "sleep 1; true");
        let dirs = manager.dirs.clone();
        let mut restarted = Manager::open(manager.data_dir.clone(), dirs).unwrap();
        assert!(restarted.is_running(&id));
        assert!(restarted.delete_app(&id, &[]).is_err());
        std::thread::sleep(std::time::Duration::from_millis(1200));
        assert!(!restarted.is_running(&id));
    }

    #[test]
    fn refuses_a_download_for_another_library() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let app = add_sample(&mut manager, tmp.path(), "Moved");
        let elsewhere = tmp.path().join("elsewhere");
        fs::create_dir_all(elsewhere.join("content")).unwrap();
        let staged = Staged::for_test(elsewhere, "9.0");
        let err = manager.finish_update(&app.manifest.id, staged).unwrap_err();
        assert!(err.to_string().contains("library folder changed"));
    }

    #[test]
    fn adopts_library_folders_and_single_appimages() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let dropped = manager.library_dir().join("Dropped In");
        fs::create_dir_all(&dropped).unwrap();
        fs::write(dropped.join("run-me.sh"), "x").unwrap();
        assert_eq!(manager.bootstrap().unwrap().unmanaged.len(), 1);

        let downloads = tmp.path().join("home/Downloads");
        fs::create_dir_all(&downloads).unwrap();
        fs::write(downloads.join("Pix-1.4.2-x86_64.AppImage"), "x").unwrap();
        fs::write(downloads.join("private.pdf"), "x").unwrap();

        let mut added = Vec::new();
        for path in [dropped, downloads.join("Pix-1.4.2-x86_64.AppImage")] {
            let found = manager.inspect_source(&path.to_string_lossy()).unwrap();
            let input = AddAppInput {
                source_dir: found.source_dir,
                executable: found.suggested_executable.unwrap(),
                name: found.name,
                description: String::new(),
                version: found.version,
                category: String::new(),
                icon: String::new(),
                color: "#123456".into(),
                data_paths: vec![],
                update_source: None,
                args: vec![],
            };
            added.push(manager.add_app(input).unwrap());
        }
        assert_eq!(added[0].manifest.id, "Dropped In");
        assert_eq!(
            (
                added[1].manifest.id.as_str(),
                added[1].manifest.version.as_str()
            ),
            ("pix", "1.4.2")
        );
        // Neighbours of an AppImage stay out of the library.
        assert_eq!(
            util::list_files(Path::new(&added[1].folder_path)).unwrap(),
            ["Pix-1.4.2-x86_64.AppImage"]
        );
        assert!(manager.bootstrap().unwrap().unmanaged.is_empty());
        // Picking something in the home folder itself must not copy all of it.
        assert!(manager.inspect_source("~").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn running_apps_are_not_deleted() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let app = add_sample(&mut manager, tmp.path(), "Busy");
        fs::write(
            Path::new(&app.folder_path).join("bin/app"),
            "#!/bin/sh\nexec sleep 0.3\n",
        )
        .unwrap();
        manager.launch_app("busy").unwrap();
        assert!(manager
            .delete_app("busy", &[])
            .unwrap_err()
            .to_string()
            .contains("Close Busy"));
        wait_closed(&mut manager, "busy");
        manager.delete_app("busy", &[]).unwrap();
    }

    #[test]
    fn interrupted_swap_is_restored() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let app = add_sample(&mut manager, tmp.path(), "Crashy");
        fs::rename(
            &app.folder_path,
            manager
                .library_dir()
                .join(".contained-backup-1234abcd-crashy"),
        )
        .unwrap();
        let reopened = make_manager(tmp.path());
        assert_eq!(reopened.bootstrap().unwrap().apps[0].manifest.id, "crashy");
    }

    /// Needs network: `cargo test -p contained-core -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn installs_from_github() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let github = |repo: &str| UpdateSource::Github {
            repo: repo.into(),
            asset: None,
            prerelease: false,
        };
        for repo in [
            "keepassxreboot/keepassxc",
            "syncthing/syncthing",
            "localsend/localsend",
        ] {
            let found = manager.fetcher().preview(github(repo)).unwrap();
            println!("{repo} {} {:?}", found.version, found.selected);
        }
        let source = github("https://github.com/BurntSushi/ripgrep");
        let staged = manager
            .fetcher()
            .fetch("new", None, &source, &mut |_| {})
            .unwrap();
        let app = manager
            .finish_install("ripgrep", source, None, staged)
            .unwrap();
        println!("{} {}", app.manifest.version, app.manifest.executable);
        let exe = Path::new(&app.folder_path).join(&app.manifest.executable);
        assert!(Command::new(exe)
            .arg("--version")
            .status()
            .unwrap()
            .success());
    }

    #[test]
    fn disabled_statistics_record_nothing() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        manager
            .update_settings(SettingsPatch {
                statistics: Some(false),
                ..Default::default()
            })
            .unwrap();
        add_sample(&mut manager, tmp.path(), "Quiet");
        #[cfg(unix)]
        assert_eq!(
            manager.launch_app("quiet").unwrap().manifest.launch_count,
            0
        );
        let boot = manager.bootstrap().unwrap();
        assert!(boot.events.is_empty() && boot.apps[0].manifest.last_launched_at.is_none());
    }

    #[test]
    fn backup_survives_a_round_trip() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        add_sample(&mut manager, tmp.path(), "Kept");
        add_sample(&mut manager, tmp.path(), "Gone");
        manager
            .update_settings(SettingsPatch {
                theme: Some("ember".into()),
                language: Some("es".into()),
                setup_done: Some(true),
                ..Default::default()
            })
            .unwrap();
        let before = manager.bootstrap().unwrap();
        let file = tmp.path().join("backup.json");
        manager.export(&file).unwrap();

        manager.delete_app("gone", &[]).unwrap();
        manager.reset().unwrap();
        let fresh = manager.bootstrap().unwrap();
        assert!(
            !fresh.settings.setup_done
                && fresh.events.is_empty()
                && fresh.settings.theme != "ember"
        );
        // Resetting keeps installed apps. Lose the details to prove they come back.
        fs::remove_dir_all(manager.library_dir().join("kept/.contained")).unwrap();

        let report = manager.import(&file, true).unwrap();
        assert_eq!((report.restored, report.missing.len()), (1, 1));
        assert_eq!(report.missing[0].name, "Gone");
        let after = manager.bootstrap().unwrap();
        assert_eq!(after.settings, before.settings);
        assert_eq!(after.apps[0].manifest.category, "Utilities");
        assert_eq!(after.events.len(), before.events.len());
    }

    #[test]
    fn replacing_takes_the_launch_history_from_the_file() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let set = |manager: &Manager, id: &str, count: u64| {
            let (mut app, folder) = manager.load_manifest(id).unwrap();
            app.launch_count = count;
            write_json(&folder.join(".contained/app.json"), &app).unwrap();
        };
        let count = |manager: &Manager, id: &str| manager.load_manifest(id).unwrap().0.launch_count;
        add_sample(&mut manager, tmp.path(), "Tool");
        add_sample(&mut manager, tmp.path(), "Tool");
        set(&manager, "tool", 1);
        let file = tmp.path().join("backup.json");
        manager.export(&file).unwrap();
        set(&manager, "tool", 5);
        manager.delete_app("tool-2", &[]).unwrap();
        add_sample(&mut manager, tmp.path(), "Later");
        set(&manager, "later", 7);

        // One "Tool" is installed, so the other one is missing and not restored twice.
        let report = manager.import(&file, false).unwrap();
        assert_eq!((report.restored, report.missing.len()), (1, 1));
        assert_eq!((count(&manager, "tool"), count(&manager, "later")), (5, 7));

        let report = manager.import(&file, true).unwrap();
        assert_eq!((report.restored, report.missing.len()), (1, 1));
        assert_eq!((count(&manager, "tool"), count(&manager, "later")), (1, 0));

        manager.reset().unwrap();
        assert_eq!(count(&manager, "tool"), 0);
    }

    #[test]
    fn apps_with_the_same_name_come_back_as_themselves() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        for (id, count) in [("tool", 1), ("tool-2", 2)] {
            add_sample(&mut manager, tmp.path(), "Tool");
            let (mut app, folder) = manager.load_manifest(id).unwrap();
            app.launch_count = count;
            app.update_source = Some(UpdateSource::Manifest {
                url: format!("https://example.test/{id}.json"),
            });
            write_json(&folder.join(".contained/app.json"), &app).unwrap();
        }
        let file = tmp.path().join("backup.json");
        manager.export(&file).unwrap();
        manager.delete_app("tool", &[]).unwrap();
        manager.delete_app("tool-2", &[]).unwrap();

        let missing = manager.import(&file, false).unwrap().missing;
        assert_eq!(missing.len(), 2);
        // An installed app is not reported as failed when only the history cannot be saved.
        let events = manager.events_path();
        fs::remove_file(&events).unwrap();
        fs::create_dir(&events).unwrap();
        for app in missing.iter().rev() {
            let (saved, source) = saved_app(&file, &app.id).unwrap();
            let dir = manager.library_dir().join(STAGING).join(&app.id);
            fs::create_dir_all(dir.join("content")).unwrap();
            fs::write(dir.join("content/tool.sh"), "new").unwrap();
            let staged = Staged::for_test(dir, "9.0");
            manager
                .finish_install("Tool", source, Some(saved), staged)
                .unwrap();
        }
        for (id, count) in [("tool", 1), ("tool-2", 2)] {
            let app = manager.load_manifest(id).unwrap().0;
            assert_eq!((app.launch_count, app.version.as_str()), (count, "9.0"));
            assert_eq!(app.executable, "tool.sh");
        }
        fs::remove_dir(&events).unwrap();
        assert!(manager.import(&file, false).unwrap().missing.is_empty());
    }

    #[test]
    fn an_app_id_cannot_leave_the_library() {
        for id in ["../up", "a/b", "a\\b", ".hidden", ""] {
            assert!(validate_app_id(id).is_err(), "{id}");
        }
        // An ordinary folder name on Linux, a drive on Windows.
        assert_eq!(validate_app_id("C:tool").is_err(), cfg!(windows));
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_import_changes_no_app() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        for name in ["Bare", "Changed", "Locked"] {
            add_sample(&mut manager, tmp.path(), name);
        }
        let file = tmp.path().join("backup.json");
        manager.export(&file).unwrap();
        // In backup order: a folder without details, one with other details, one that fails.
        let mut backup: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        let apps = backup["apps"].as_array_mut().unwrap();
        apps.sort_by_key(|app| app["id"].to_string());
        apps[1]["category"] = "From the backup".into();
        apps.insert(1, apps[1].clone());
        fs::write(&file, backup.to_string()).unwrap();
        let details = |id: &str| manager.library_dir().join(id).join(".contained/app.json");
        let (bare, changed) = (details("bare"), details("changed"));
        fs::remove_file(&bare).unwrap();
        let before = fs::read(&changed).unwrap();
        let locked = details("locked").parent().unwrap().to_path_buf();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();

        let result = manager.import(&file, false);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.is_err());
        assert!(!bare.exists());
        assert_eq!(fs::read(&changed).unwrap(), before);

        // The history is the last file written.
        let events = manager.events_path();
        fs::remove_file(&events).unwrap();
        fs::create_dir(&events).unwrap();
        let settings = fs::read(manager.settings_path()).ok();
        let known = manager.events.len();
        assert!(manager.import(&file, true).is_err());
        assert!(!bare.exists() && !manager.settings.setup_done);
        assert_eq!(fs::read(&changed).unwrap(), before);
        assert_eq!(fs::read(manager.settings_path()).ok(), settings);
        assert_eq!(manager.events.len(), known);
        fs::remove_dir(&events).unwrap();
        manager.import(&file, false).unwrap();
        assert!(bare.exists() && fs::read(&changed).unwrap() != before);
    }

    #[test]
    fn a_missing_library_is_not_an_empty_one() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        add_sample(&mut manager, tmp.path(), "Away");
        let file = tmp.path().join("backup.json");
        manager.export(&file).unwrap();
        let before = fs::read(&file).unwrap();
        fs::rename(manager.library_dir(), tmp.path().join("unplugged")).unwrap();
        assert!(manager.export(&file).is_err());
        assert!(manager.import(&file, true).is_err());
        assert!(manager.clear_history().is_err());
        assert!(manager.reset().is_err());
        assert_eq!(fs::read(&file).unwrap(), before);
        assert!(!manager.bootstrap().unwrap().events.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn an_executable_cannot_link_outside_its_folder() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let secret = tmp.path().join("secret.txt");
        fs::write(&secret, "private").unwrap();
        fs::set_permissions(&secret, fs::Permissions::from_mode(0o600)).unwrap();
        let dropped = manager.library_dir().join("Dropped");
        for source in [tmp.path().join("downloads/Tool"), dropped] {
            fs::create_dir_all(&source).unwrap();
            symlink(tmp.path(), source.join("bin")).unwrap();
            let tricky = source.join("bin\\secret.txt");
            fs::write(&tricky, "#!/bin/sh").unwrap();
            fs::set_permissions(&tricky, fs::Permissions::from_mode(0o755)).unwrap();
            let path = source.to_string_lossy().to_string();
            let found = manager.inspect_source(&path).unwrap();
            assert!(found.executables.is_empty());
            let input = AddAppInput {
                source_dir: path,
                executable: "bin/secret.txt".into(),
                name: "Tool".into(),
                description: String::new(),
                version: "1".into(),
                category: String::new(),
                icon: String::new(),
                color: "#5865f2".into(),
                data_paths: Vec::new(),
                update_source: None,
                args: Vec::new(),
            };
            let err = manager.add_app(input).unwrap_err();
            assert!(err.to_string().contains("outside the app folder"), "{err}");
        }
        let mode = fs::metadata(&secret).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert!(!manager.library_dir().join("tool").exists());
    }

    #[test]
    fn bad_backups_change_nothing() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        add_sample(&mut manager, tmp.path(), "Safe");
        let file = tmp.path().join("backup.json");
        manager.export(&file).unwrap();
        let good = fs::read_to_string(&file).unwrap();
        for bad in [
            "{ not json".to_string(),
            good.replace("\"Contained\"", "\"Other\""),
            good.replace("\"formatVersion\": 1", "\"formatVersion\": 2"),
            good.replace("bin/app", "../../outside"),
            good.replace("\"id\": \"safe\"", "\"id\": \"../safe\""),
        ] {
            assert_ne!(bad, good);
            fs::write(&file, bad).unwrap();
            assert!(manager.import(&file, true).is_err());
        }
        assert_eq!(
            manager.bootstrap().unwrap().apps[0].manifest.executable,
            "bin/app"
        );
    }

    #[test]
    fn damaged_files_and_missing_drives_do_not_block_the_start() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let app = add_sample(&mut manager, tmp.path(), "Broken");
        manager
            .update_settings(SettingsPatch {
                setup_done: Some(true),
                ..Default::default()
            })
            .unwrap();
        fs::write(tmp.path().join("data/events.json"), "[{").unwrap();
        fs::write(Path::new(&app.folder_path).join(".contained/app.json"), "{").unwrap();
        let manager = make_manager(tmp.path());
        assert!(tmp.path().join("data/events.json.broken").is_file());
        assert_eq!(manager.bootstrap().unwrap().unmanaged.len(), 1);
        assert!(
            !manager
                .inspect_source(&app.folder_path)
                .unwrap()
                .already_managed
        );

        fs::rename(manager.library_dir(), tmp.path().join("unplugged")).unwrap();
        let boot = make_manager(tmp.path()).bootstrap().unwrap();
        assert!(boot.library.missing && boot.apps.is_empty());
    }

    /// A release waiting in the library, as [`Fetcher::fetch`] leaves it.
    fn staged(manager: &Manager, version: &str, files: &[(&str, &str)]) -> Staged {
        let dir = manager.library_dir().join(STAGING).join(version);
        for (name, body) in files {
            let path = dir.join("content").join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, body).unwrap();
        }
        Staged::for_test(dir, version)
    }

    fn manifest_source() -> UpdateSource {
        UpdateSource::Manifest {
            url: "https://example.test/tool.json".into(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn read_only_folders_can_be_updated_and_deleted() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let folder = PathBuf::from(add_sample(&mut manager, tmp.path(), "Sealed").folder_path);
        let seal = |folder: &Path| {
            fs::create_dir_all(folder.join("lib")).unwrap();
            fs::write(folder.join("lib/a.so"), "x").unwrap();
            fs::set_permissions(folder.join("lib"), fs::Permissions::from_mode(0o555)).unwrap();
        };
        let names = |manager: &Manager| -> Vec<String> {
            let entries = fs::read_dir(manager.library_dir()).unwrap();
            let name = |e: fs::DirEntry| e.file_name().to_string_lossy().into_owned();
            entries.map(|e| name(e.unwrap())).collect()
        };
        seal(&folder);
        let update = staged(&manager, "2.0", &[("bin/app", "2")]);
        manager.finish_update("sealed", update).unwrap();
        assert!(!names(&manager).iter().any(|name| name.contains("backup")));
        manager.delete_app("sealed", &[]).unwrap();
        assert!(!folder.exists());

        // Leftovers that cannot be removed must not stop the next start.
        let stuck = manager.library_dir().join(".contained-backup-1234abcd-old");
        fs::create_dir_all(manager.library_dir().join("old")).unwrap();
        seal(&stuck);
        make_manager(tmp.path());
        assert!(!stuck.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_delete_keeps_the_whole_app() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let folder = PathBuf::from(add_sample(&mut manager, tmp.path(), "Stuck").folder_path);
        let before = util::list_files(&folder).unwrap();
        // Nothing can leave this library, as on Windows while a file of the app is open.
        fs::set_permissions(manager.library_dir(), fs::Permissions::from_mode(0o555)).unwrap();
        let result = manager.delete_app("stuck", &[]);
        fs::set_permissions(manager.library_dir(), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.is_err());
        assert_eq!(util::list_files(&folder).unwrap(), before);
        assert_eq!(manager.bootstrap().unwrap().apps.len(), 1);
    }

    #[test]
    fn a_finished_change_is_no_error_when_history_cannot_be_saved() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        add_sample(&mut manager, tmp.path(), "Done");
        fs::remove_file(manager.events_path()).unwrap();
        fs::create_dir(manager.events_path()).unwrap();
        let update = staged(&manager, "2.0", &[("bin/app", "2")]);
        manager.finish_update("done", update).unwrap();
        manager.delete_app("done", &[]).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn an_update_skips_sockets_but_never_drops_unreadable_files() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let folder = PathBuf::from(add_sample(&mut manager, tmp.path(), "Chatty").folder_path);
        // A crashed app leaves its socket behind.
        for socket in ["data/ipc.sock", "main.sock"] {
            std::os::unix::net::UnixListener::bind(folder.join(socket)).unwrap();
        }
        let update = staged(&manager, "2.0", &[("bin/app", "2")]);
        manager.finish_update("chatty", update).unwrap();
        assert_eq!(
            fs::read(folder.join("data/notes.txt")).unwrap(),
            b"user notes"
        );

        let private = folder.join("private");
        fs::create_dir(&private).unwrap();
        fs::write(private.join("save.db"), "mine").unwrap();
        fs::set_permissions(&private, fs::Permissions::from_mode(0o000)).unwrap();
        let update = staged(&manager, "3.0", &[("bin/app", "3")]);
        let result = manager.finish_update("chatty", update);
        fs::set_permissions(&private, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(result.is_err());
        assert_eq!(fs::read(private.join("save.db")).unwrap(), b"mine");
    }

    #[test]
    fn an_update_keeps_the_users_own_start_script() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let first = staged(&manager, "1.0", &[("tool.sh", "1")]);
        let app = manager
            .finish_install("Tool", manifest_source(), None, first)
            .unwrap();
        let folder = PathBuf::from(&app.folder_path);
        fs::write(folder.join("mine.sh"), "wrapper").unwrap();
        let (mut manifest, _) = manager.load_manifest("tool").unwrap();
        manifest.executable = "mine.sh".into();
        write_json(&folder.join(".contained/app.json"), &manifest).unwrap();

        let second = staged(&manager, "2.0", &[("tool.sh", "2")]);
        let app = manager.finish_update("tool", second).unwrap();
        assert_eq!(app.manifest.executable, "mine.sh");
        assert_eq!(fs::read(folder.join("mine.sh")).unwrap(), b"wrapper");
    }

    #[test]
    fn choosing_the_same_library_keeps_a_running_download() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let download = staged(&manager, "1.0", &[("tool.sh", "1")]);
        manager
            .update_settings(SettingsPatch {
                library_dir: Some(manager.library_dir().to_string_lossy().into_owned()),
                ..Default::default()
            })
            .unwrap();
        manager
            .finish_install("Tool", manifest_source(), None, download)
            .unwrap();
    }

    #[test]
    fn an_import_forgets_checks_of_the_old_source() {
        let tmp = TempDir::new().unwrap();
        let mut manager = make_manager(tmp.path());
        let first = staged(&manager, "1.0", &[("tool.sh", "1")]);
        manager
            .finish_install("Tool", manifest_source(), None, first)
            .unwrap();
        let file = tmp.path().join("backup.json");
        manager.export(&file).unwrap();
        let check: UpdateCheck = serde_json::from_value(serde_json::json!({
            "appId": "tool", "currentVersion": "1.0", "latestVersion": "2.0", "available": true,
            "assetUrl": "https://example.test/tool.zip", "checkedAt": now_rfc3339(),
        }))
        .unwrap();
        manager.store_checks(vec![check]).unwrap();
        let available = |manager: &Manager| manager.bootstrap().unwrap().library.updates_available;
        manager.import(&file, false).unwrap();
        assert_eq!(available(&manager), 1);
        let moved = fs::read_to_string(&file)
            .unwrap()
            .replace("tool.json", "new.json");
        fs::write(&file, moved).unwrap();
        manager.import(&file, false).unwrap();
        assert_eq!(available(&manager), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn apps_do_not_inherit_the_appimage_environment() {
        let vars = |list: &[(&str, &str)]| -> Vec<(OsString, OsString)> {
            let own = |(name, value): &(&str, &str)| (name.into(), value.into());
            list.iter().map(own).collect()
        };
        let inherited = [
            ("HOME", "/home/u"),
            ("PROXY", "http://127.0.0.1:80"),
            ("GTK_THEME", "Adwaita:light"),
            ("PATH", "/m/usr/bin:/usr/bin:/mine"),
            ("LD_LIBRARY_PATH", "/m/usr/lib/:"),
        ];
        assert!(appimage_leftovers(vars(&inherited)).is_empty());
        let mut inherited = inherited.to_vec();
        inherited.push(("APPDIR", "/m"));
        assert_eq!(
            appimage_leftovers(vars(&inherited)),
            [
                ("GTK_THEME".into(), None),
                ("PATH".into(), Some("/usr/bin:/mine".into())),
                ("LD_LIBRARY_PATH".into(), None),
                ("APPDIR".into(), None),
            ]
        );
    }
}
