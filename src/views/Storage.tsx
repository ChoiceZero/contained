import { useState } from 'react';
import { FolderOpen, Trash2 } from 'lucide-react';
import type { AppView, StorageEntry } from '../types';
import { backend } from '../lib/backend';
import { formatBytes } from '../lib/format';
import { t } from '../lib/i18n';
import { AppIcon, Dialog, Empty, Header, type Shell } from '../ui';

const PARTS = [
  { key: 'app', label: 'storage.app' },
  { key: 'inside', label: 'storage.inside' },
  { key: 'outside', label: 'storage.outside' },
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
      <Header title={t('nav.storage')}>
        <span className="muted">
          {t('storage.summary', {
            inside: formatBytes(library.totalBytes),
            outside: formatBytes(library.outsideBytes),
          })}
        </span>
      </Header>
      <div className="scroll page">
        {apps.length === 0 && <Empty title={t('storage.emptyTitle')} text={t('storage.emptyText')} />}
        {apps.length > 0 && (
          <div className="legend">
            {PARTS.map((part) => (
              <span key={part.key}>
                <i className={`fill-${part.key}`} /> {t(part.label)}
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
                    <i key={key} className={`fill-${key}`} style={{ flexGrow: bytes }} title={`${t(label)}: ${formatBytes(bytes)}`} />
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
      t('busy.clearing'),
      () => backend.deleteData(app.id, [entry.path]),
      t('cleared', { path: entry.displayPath }),
    );
    if (ok) setClearing(null);
  };
  return (
    <div className="data-list">
      {entries.map((entry) => (
        <div key={entry.path} className="data-row">
          <span className="grow">
            <span className="mono">{entry.kind === 'install' ? t('storage.app') : entry.displayPath}</span>
            <span className="muted">
              {t(
                entry.kind === 'outside'
                  ? 'storage.kindOutside'
                  : entry.kind === 'inFolder'
                    ? 'storage.kindInside'
                    : 'storage.kindProgram',
              )}
            </span>
          </span>
          <span className="num">{formatBytes(entry.bytes)}</span>
          <button
            className="icon-button"
            aria-label={t('openPath', { path: entry.displayPath })}
            title={t('open')}
            onClick={() => void backend.openFolder(entry.path).catch(shell.fail)}
          >
            <FolderOpen size={13} />
          </button>
          <button
            className="icon-button"
            aria-label={t('clearPath', { path: entry.displayPath })}
            title={t('clear')}
            style={{ visibility: entry.deletable ? undefined : 'hidden' }}
            disabled={!!shell.busy[app.id]}
            onClick={() => setClearing(entry)}
          >
            <Trash2 size={13} />
          </button>
        </div>
      ))}
      <details className="watched">
        <summary>{t('storage.watched', { count: app.storage.watched.length })}</summary>
        {app.storage.watched.map((path) => (
          <div key={path} className="mono muted">
            {path}
          </div>
        ))}
      </details>
      {clearing && (
        <Dialog title={t('clear.title')} onClose={() => setClearing(null)}>
          <p>
            {t('clear.text', { path: clearing.displayPath, size: formatBytes(clearing.bytes), name: app.name })}
          </p>
          {clearing.kind === 'outside' && (
            <p className="hint">{t('storage.shared')}</p>
          )}
          <div className="dialog-actions">
            <button onClick={() => setClearing(null)}>{t('cancel')}</button>
            <button className="danger-solid" disabled={!!shell.busy[app.id]} onClick={() => void clear(clearing)}>
              {t('clear.confirm')}
            </button>
          </div>
        </Dialog>
      )}
    </div>
  );
}
