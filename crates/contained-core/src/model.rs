use serde::{Deserialize, Serialize};

fn default_icon() -> String {
    "box".into()
}

fn default_color() -> String {
    "#5865f2".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default)]
    pub library_dir: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    /// Interface language. `None` follows the system.
    #[serde(default)]
    pub language: Option<String>,
    /// Shows the library as tiles instead of a list.
    #[serde(default)]
    pub grid: bool,
    /// Records launches and activity on this computer.
    #[serde(default = "default_true")]
    pub statistics: bool,
    /// Settings files from before the setup page count as set up.
    #[serde(default = "default_true")]
    pub setup_done: bool,
}

fn default_theme() -> String {
    "midnight".into()
}

fn default_true() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            library_dir: String::new(),
            theme: default_theme(),
            accent: None,
            auto_check_updates: true,
            language: None,
            grid: false,
            statistics: true,
            setup_done: false,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    #[serde(default)]
    pub library_dir: Option<String>,
    #[serde(default)]
    pub theme: Option<String>,
    /// An empty string resets the accent back to the theme default.
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub auto_check_updates: Option<bool>,
    /// An empty string follows the system language again.
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub grid: Option<bool>,
    #[serde(default)]
    pub statistics: Option<bool>,
    #[serde(default)]
    pub setup_done: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UpdateSource {
    Github {
        repo: String,
        #[serde(default)]
        asset: Option<String>,
        #[serde(default)]
        prerelease: bool,
    },
    Manifest {
        url: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppManifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub version: String,
    /// Executable path relative to the app folder. Always uses `/` separators.
    pub executable: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub category: String,
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default)]
    pub hidden: bool,
    /// In-folder data locations, relative to the app folder.
    #[serde(default)]
    pub data_paths: Vec<String>,
    #[serde(default)]
    pub update_source: Option<UpdateSource>,
    #[serde(default)]
    pub added_at: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub last_launched_at: Option<String>,
    #[serde(default)]
    pub launch_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddAppInput {
    pub source_dir: String,
    pub executable: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub version: String,
    #[serde(default)]
    pub category: String,
    #[serde(default = "default_icon")]
    pub icon: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default)]
    pub data_paths: Vec<String>,
    #[serde(default)]
    pub update_source: Option<UpdateSource>,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAppInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub version: String,
    #[serde(default)]
    pub category: String,
    pub icon: String,
    pub color: String,
    pub executable: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub data_paths: Vec<String>,
    #[serde(default)]
    pub update_source: Option<UpdateSource>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum StorageKind {
    Install,
    Metadata,
    InFolder,
    Outside,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageEntry {
    pub path: String,
    pub display_path: String,
    pub label: String,
    pub kind: StorageKind,
    pub bytes: u64,
    pub exists: bool,
    pub deletable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageReport {
    pub app_id: String,
    pub entries: Vec<StorageEntry>,
    pub install_bytes: u64,
    pub metadata_bytes: u64,
    pub in_folder_bytes: u64,
    pub outside_bytes: u64,
    pub total_bytes: u64,
    pub watched: Vec<String>,
    pub scanned_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    pub app_id: String,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub available: bool,
    #[serde(default)]
    pub prerelease: bool,
    pub published_at: Option<String>,
    pub notes: Option<String>,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub asset_size: Option<u64>,
    pub sha256: Option<String>,
    pub release_url: Option<String>,
    pub checked_at: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppView {
    #[serde(flatten)]
    pub manifest: AppManifest,
    pub folder_path: String,
    pub folder_bytes: u64,
    pub storage: StorageReport,
    pub update: Option<UpdateCheck>,
    pub executable_exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySummary {
    pub path: String,
    /// The folder is gone, for example on an unplugged drive.
    pub missing: bool,
    pub app_count: usize,
    pub hidden_count: usize,
    pub total_bytes: u64,
    pub data_bytes: u64,
    pub outside_bytes: u64,
    pub updates_available: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemInfo {
    pub os: String,
    pub arch: String,
    pub home_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub settings: Settings,
    pub apps: Vec<AppView>,
    /// Folders inside the library that have not been set up yet.
    pub unmanaged: Vec<String>,
    pub events: Vec<ActivityEvent>,
    pub library: LibrarySummary,
    pub system: SystemInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExeCandidate {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataCandidate {
    pub path: String,
    pub bytes: u64,
    pub exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalCandidate {
    pub label: String,
    pub path: String,
    pub display_path: String,
    pub exists: bool,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInspection {
    pub source_dir: String,
    pub name: String,
    pub version: String,
    pub executables: Vec<ExeCandidate>,
    pub suggested_executable: Option<String>,
    pub in_folder_data: Vec<DataCandidate>,
    pub external_data: Vec<ExternalCandidate>,
    pub total_bytes: u64,
    pub already_managed: bool,
    /// Sits directly in the library folder, so adding it copies nothing.
    pub in_library: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEvent {
    pub id: String,
    pub kind: String,
    pub app_id: Option<String>,
    pub app_name: String,
    pub message: String,
    pub timestamp: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum UpdateStage {
    Checking,
    Downloading,
    Verifying,
    Extracting,
    Installing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub app_id: String,
    pub stage: UpdateStage,
    pub downloaded: Option<u64>,
    pub total: Option<u64>,
    pub message: String,
}

/// What a release source currently offers, shown before installing a new app.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleasePreview {
    pub name: String,
    pub version: String,
    pub prerelease: bool,
    pub published_at: Option<String>,
    pub notes: Option<String>,
    pub release_url: Option<String>,
    /// Asset picked for this system, if one fits.
    pub selected: Option<String>,
    pub assets: Vec<AssetChoice>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetChoice {
    pub name: String,
    pub size: Option<u64>,
    /// Filter that keeps matching this asset in later versions.
    pub filter: String,
}

/// Settings, app details and history in one file. App files are not part of it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub app: String,
    pub format_version: u32,
    pub exported_at: String,
    pub settings: Settings,
    pub apps: Vec<AppManifest>,
    pub events: Vec<ActivityEvent>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub restored: usize,
    /// Apps in the backup that are not installed here.
    pub missing: Vec<MissingApp>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingApp {
    /// The id in the backup. Names can repeat.
    pub id: String,
    pub name: String,
    pub update_source: Option<UpdateSource>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseNotes {
    pub version: String,
    pub published_at: Option<String>,
    pub notes: Option<String>,
    pub url: Option<String>,
}
