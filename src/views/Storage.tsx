import { useState } from 'react';
import { FolderOpen, Trash2 } from 'lucide-react';
import type { AppView, StorageEntry } from '../types';
import { backend } from '../lib/backend';
import { formatBytes } from '../lib/format';
import { AppIcon, Dialog, Empty, Header, type Shell } from '../ui';

const PARTS = [
  { key: 'app', label: 'App files' },
  { key: 'inside', label: 'Data in folder' },
  { key: 'outside', label: 'Data outside' },
] as const;

const sizes = (app: AppView) => ({
  app: app.storage.installBytes + app.storage.metadataBytes,
  inside: app.storage.inFolderBytes,
  outside: app.storage.outsideBytes,
});

export function Storage({ shell }: { shell: Shell }) {
  const { apps, library } = shell.data;
  const sorted = [...apps].sort((a, b) => b.storage.totalBytes - a.storage.totalBytes);
  const largest = sorted[0]?.storage.totalBytes || 1;
  return (
    <>
      <Header title="Storage">
        <span className="muted">
          {formatBytes(library.totalBytes)} in the library, {formatBytes(library.outsideBytes)} outside it
        </span>
      </Header>
      <div className="scroll page">
        {apps.length === 0 && <Empty title="Nothing stored" text="Add an app to see what it keeps and where." />}
        {apps.length > 0 && (
          <div className="legend">
            {PARTS.map((part) => (
              <span key={part.key}>
                <i className={`fill-${part.key}`} /> {part.label}
              </span>
            ))}
          </div>
        )}
        {sorted.map((app) => (
          <details key={app.id} className="storage-app">
            <summary>
              <AppIcon app={app} size={22} />
              <span className="row-name">{app.name}</span>
              <span className="bar" style={{ width: `${(app.storage.totalBytes / largest) * 100}%` }}>
                {PARTS.map(({ key, label }) => {
                  const bytes = sizes(app)[key];
                  return bytes ? (
                    <i key={key} className={`fill-${key}`} style={{ flexGrow: bytes }} title={`${label}: ${formatBytes(bytes)}`} />
                  ) : null;
                })}
              </span>
              <span className="num">{formatBytes(app.storage.totalBytes)}</span>
            </summary>
            <DataList app={app} shell={shell} />
          </details>
        ))}
      </div>
    </>
  );
}

/** Where an app keeps its files, with a way to open or clear each data location. */
export function DataList({ app, shell }: { app: AppView; shell: Shell }) {
  const [clearing, setClearing] = useState<StorageEntry | null>(null);
  const entries = app.storage.entries.filter((entry) => entry.kind !== 'metadata');
  const clear = async (entry: StorageEntry) => {
    const ok = await shell.run(
      app.id,
      'Clearing data',
      () => backend.deleteData(app.id, [entry.path]),
      `Cleared ${entry.displayPath}`,
    );
    if (ok) setClearing(null);
  };
  return (
    <div className="data-list">
      {entries.map((entry) => (
        <div key={entry.path} className="data-row">
          <span className="grow">
            <span className="mono">{entry.kind === 'install' ? 'App files' : entry.displayPath}</span>
            <span className="muted">
              {entry.kind === 'outside' ? 'Outside the folder' : entry.kind === 'inFolder' ? 'In the folder' : 'Program'}
            </span>
          </span>
          <span className="num">{formatBytes(entry.bytes)}</span>
          <button
            className="icon-button"
            aria-label={`Open ${entry.displayPath}`}
            title="Open"
            onClick={() => void backend.openFolder(entry.path).catch(shell.fail)}
          >
            <FolderOpen size={13} />
          </button>
          <button
            className="icon-button"
            aria-label={`Clear ${entry.displayPath}`}
            title="Clear"
            style={{ visibility: entry.deletable ? undefined : 'hidden' }}
            disabled={!!shell.busy[app.id]}
            onClick={() => setClearing(entry)}
          >
            <Trash2 size={13} />
          </button>
        </div>
      ))}
      <details className="watched">
        <summary>{app.storage.watched.length} outside locations checked by name</summary>
        {app.storage.watched.map((path) => (
          <div key={path} className="mono muted">
            {path}
          </div>
        ))}
      </details>
      {clearing && (
        <Dialog title="Clear this data?" onClose={() => setClearing(null)}>
          <p>
            This permanently deletes <span className="mono">{clearing.displayPath}</span>,{' '}
            {formatBytes(clearing.bytes)}. {app.name} will start without it.
          </p>
          {clearing.kind === 'outside' && (
            <p className="hint">Matched by name. A regular install of the same app may use this folder too.</p>
          )}
          <div className="dialog-actions">
            <button onClick={() => setClearing(null)}>Cancel</button>
            <button className="danger-solid" disabled={!!shell.busy[app.id]} onClick={() => void clear(clearing)}>
              Clear data
            </button>
          </div>
        </Dialog>
      )}
    </div>
  );
}
