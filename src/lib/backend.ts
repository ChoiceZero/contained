import { getVersion } from '@tauri-apps/api/app';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open, save } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import { translateMessage } from './i18n';
import type {
  AddAppInput,
  Bootstrap,
  ImportReport,
  ReleaseNotes,
  ReleasePreview,
  SettingsPatch,
  SourceInspection,
  UpdateAppInput,
  UpdateCheck,
  UpdateProgress,
  UpdateSource,
} from '../types';

/** Commands in src-tauri/src/lib.rs. Every change returns the refreshed library. */
export const backend = {
  bootstrap: () => invoke<Bootstrap>('bootstrap'),
  inspectSource: (path: string) => invoke<SourceInspection>('inspect_source', { path }),
  addApp: (input: AddAppInput) => invoke<Bootstrap>('add_app', { input }),
  updateApp: (id: string, patch: UpdateAppInput) => invoke<Bootstrap>('update_app', { id, patch }),
  launchApp: (id: string) => invoke<Bootstrap>('launch_app', { id }),
  setHidden: (id: string, hidden: boolean) => invoke<Bootstrap>('set_hidden', { id, hidden }),
  deleteApp: (id: string, externalPaths: string[]) =>
    invoke<Bootstrap>('delete_app', { id, externalPaths }),
  deleteData: (id: string, paths: string[]) => invoke<Bootstrap>('delete_data', { id, paths }),
  checkUpdates: (ids: string[] | null) => invoke<Bootstrap>('check_updates', { ids }),
  previewRelease: (source: UpdateSource) => invoke<ReleasePreview>('preview_release', { source }),
  installRelease: (name: string, source: UpdateSource) =>
    invoke<Bootstrap>('install_release', { name, source }),
  reinstall: (path: string, id: string) => invoke<Bootstrap>('reinstall', { path, id }),
  installUpdate: (id: string) => invoke<Bootstrap>('install_update', { id }),
  updateSettings: (patch: SettingsPatch) => invoke<Bootstrap>('update_settings', { patch }),
  clearHistory: () => invoke<Bootstrap>('clear_history'),
  reset: () => invoke<Bootstrap>('reset'),
  exportBackup: (path: string) => invoke<void>('export_backup', { path }),
  importBackup: (path: string, replace: boolean) =>
    invoke<ImportReport>('import_backup', { path, replace }),
  checkSelf: (force: boolean) => invoke<UpdateCheck>('check_self', { force }),
  changelog: () => invoke<ReleaseNotes[]>('changelog'),
  version: () => getVersion(),
  openFolder: (path: string) => invoke<void>('open_folder', { path }),
  openUrl: (url: string) => openUrl(url),
  pick: (kind: 'folder' | 'file', title: string) =>
    open({ directory: kind === 'folder', multiple: false, title }),
  pickBackup: () => open({ multiple: false, filters: [{ name: 'JSON', extensions: ['json'] }] }),
  saveBackup: () =>
    save({ defaultPath: 'contained-backup.json', filters: [{ name: 'JSON', extensions: ['json'] }] }),
  onProgress(listener: (progress: UpdateProgress) => void): () => void {
    const stop = listen<UpdateProgress>('update-progress', (event) => listener(event.payload));
    return () => void stop.then((unlisten) => unlisten());
  },
};

export function errorMessage(error: unknown): string {
  return translateMessage(error instanceof Error ? error.message : String(error));
}
