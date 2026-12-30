export type UpdateSource =
  | { kind: 'github'; repo: string; asset?: string | null; prerelease?: boolean }
  | { kind: 'manifest'; url: string };

export interface Settings {
  libraryDir: string;
  theme: string;
  accent: string | null;
  autoCheckUpdates: boolean;
  language: string | null;
  grid: boolean;
  statistics: boolean;
  setupDone: boolean;
}

export interface SettingsPatch {
  libraryDir?: string;
  theme?: string;
  accent?: string;
  autoCheckUpdates?: boolean;
  language?: string;
  grid?: boolean;
  statistics?: boolean;
  setupDone?: boolean;
}

export type StorageKind = 'install' | 'metadata' | 'inFolder' | 'outside';

export interface StorageEntry {
  path: string;
  displayPath: string;
  label: string;
  kind: StorageKind;
  bytes: number;
  exists: boolean;
  deletable: boolean;
}

export interface StorageReport {
  appId: string;
  entries: StorageEntry[];
  installBytes: number;
  metadataBytes: number;
  inFolderBytes: number;
  outsideBytes: number;
  totalBytes: number;
  watched: string[];
  scannedAt: string;
}

export interface UpdateCheck {
  appId: string;
  currentVersion: string;
  latestVersion: string | null;
  available: boolean;
  prerelease: boolean;
  publishedAt: string | null;
  notes: string | null;
  assetName: string | null;
  assetUrl: string | null;
  assetSize: number | null;
  sha256: string | null;
  releaseUrl: string | null;
  checkedAt: string;
  error: string | null;
}

export interface AppFields {
  id: string;
  name: string;
  description: string;
  version: string;
  executable: string;
  args: string[];
  category: string;
  icon: string;
  color: string;
  hidden: boolean;
  dataPaths: string[];
  updateSource: UpdateSource | null;
  addedAt: string;
  updatedAt: string;
  lastLaunchedAt: string | null;
  launchCount: number;
}

export interface AppView extends AppFields {
  folderPath: string;
  folderBytes: number;
  storage: StorageReport;
  update: UpdateCheck | null;
  executableExists: boolean;
}

export interface ActivityEvent {
  id: string;
  kind: string;
  appId: string | null;
  appName: string;
  message: string;
  timestamp: string;
}

export interface LibrarySummary {
  path: string;
  missing: boolean;
  appCount: number;
  hiddenCount: number;
  totalBytes: number;
  dataBytes: number;
  outsideBytes: number;
  updatesAvailable: number;
}

export interface SystemInfo {
  os: string;
  arch: string;
  homeDir: string;
}

export interface Bootstrap {
  settings: Settings;
  apps: AppView[];
  unmanaged: string[];
  events: ActivityEvent[];
  library: LibrarySummary;
  system: SystemInfo;
}

export interface ExeCandidate {
  path: string;
  name: string;
  sizeBytes: number;
}

export interface DataCandidate {
  path: string;
  bytes: number;
  exists: boolean;
}

export interface ExternalCandidate {
  label: string;
  path: string;
  displayPath: string;
  exists: boolean;
  bytes: number;
}

export interface SourceInspection {
  sourceDir: string;
  name: string;
  version: string;
  executables: ExeCandidate[];
  suggestedExecutable: string | null;
  inFolderData: DataCandidate[];
  externalData: ExternalCandidate[];
  totalBytes: number;
  alreadyManaged: boolean;
  inLibrary: boolean;
}

export interface AddAppInput {
  sourceDir: string;
  executable: string;
  name: string;
  description: string;
  version: string;
  category: string;
  icon: string;
  color: string;
  dataPaths: string[];
  updateSource: UpdateSource | null;
  args: string[];
}

export interface UpdateAppInput {
  name: string;
  description: string;
  version: string;
  category: string;
  icon: string;
  color: string;
  executable: string;
  args: string[];
  dataPaths: string[];
  updateSource: UpdateSource | null;
}

export type UpdateStage =
  | 'checking'
  | 'downloading'
  | 'verifying'
  | 'extracting'
  | 'installing';

export interface UpdateProgress {
  appId: string;
  stage: UpdateStage;
  downloaded: number | null;
  total: number | null;
  message: string;
}

export interface AssetChoice {
  name: string;
  size: number | null;
  filter: string;
}

export interface ReleasePreview {
  name: string;
  version: string;
  prerelease: boolean;
  publishedAt: string | null;
  notes: string | null;
  releaseUrl: string | null;
  selected: string | null;
  assets: AssetChoice[];
}

export interface ImportReport {
  restored: number;
  missing: { id: string; name: string; updateSource: UpdateSource | null }[];
}

export interface ReleaseNotes {
  version: string;
  publishedAt: string | null;
  notes: string | null;
  url: string | null;
}
