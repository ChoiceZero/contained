import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { open } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import type {
  AddAppInput,
  Bootstrap,
  ReleasePreview,
  SettingsPatch,
  SourceInspection,
  UpdateAppInput,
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
  installUpdate: (id: string) => invoke<Bootstrap>('install_update', { id }),
  updateSettings: (patch: SettingsPatch) => invoke<Bootstrap>('update_settings', { patch }),
  clearEvents: () => invoke<Bootstrap>('clear_events'),
  openFolder: (path: string) => invoke<void>('open_folder', { path }),
  openUrl: (url: string) => openUrl(url),
  pick: (kind: 'folder' | 'file', title: string) =>
    open({ directory: kind === 'folder', multiple: false, title }),
  onProgress(listener: (progress: UpdateProgress) => void): () => void {
    const stop = listen<UpdateProgress>('update-progress', (event) => listener(event.payload));
    return () => void stop.then((unlisten) => unlisten());
  },
};

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
