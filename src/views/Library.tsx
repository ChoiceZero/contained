import { useState, type KeyboardEvent } from 'react';
import { ExternalLink, Eye, EyeOff, FolderOpen, LayoutGrid, List, Pencil, Play, Trash2 } from 'lucide-react';
import type { AppView, UpdateAppInput } from '../types';
import { backend } from '../lib/backend';
import { formatBytes, formatDate, joinArgs, relativeTime, splitArgs } from '../lib/format';
import { t } from '../lib/i18n';
import {
  AppIcon,
  Dialog,
  Empty,
  Field,
  Header,
  ProgressBar,
  SourceFields,
  categoryName,
  draftFrom,
  toSource,
  type Shell,
} from '../ui';
import { DataList } from './Storage';

export function Library({ shell, hidden, initial }: { shell: Shell; hidden: boolean; initial?: string }) {
  const [query, setQuery] = useState('');
  const [selectedId, setSelectedId] = useState(initial);
  const { grid } = shell.data.settings;
  const { library } = shell.data;
  const all = shell.data.apps.filter((app) => app.hidden === hidden);
  const needle = query.trim().toLowerCase();
  const apps = all.filter((app) => `${app.name} ${categoryName(app.category)}`.toLowerCase().includes(needle));
  // Tiles are one continuous grid. Most categories hold one or two apps, which would leave rows half empty.
  const groups = grid ? [null] : [...new Set(apps.map((app) => app.category))].sort();
  const selected = apps.find((app) => app.id === selectedId);

  const onKey = (event: KeyboardEvent<HTMLElement>) => {
    const items = [...event.currentTarget.querySelectorAll<HTMLElement>('[data-app]')];
    const current = document.activeElement as HTMLElement;
    const index = items.indexOf(current);
    if (index < 0) return;
    const next =
      event.key === 'ArrowDown' || event.key === 'ArrowUp'
        ? below(current, event.key === 'ArrowDown' ? items.slice(index + 1) : items.slice(0, index).reverse())
        : grid && (event.key === 'ArrowRight' || event.key === 'ArrowLeft')
          ? items[index + (event.key === 'ArrowRight' ? 1 : -1)]
          : undefined;
    if (!next) return;
    event.preventDefault();
    next.focus();
    next.click();
  };

  return (
    <>
      <Header title={t(hidden ? 'nav.hidden' : 'nav.library')} count={all.length}>
        <input
          type="search"
          aria-label={t('library.filter')}
          placeholder={t('library.filter')}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        <div className="switch" role="group" aria-label={t('library.view')}>
          {([false, true] as const).map((tiles) => (
            <button
              key={String(tiles)}
              className="icon-button"
              aria-label={t(tiles ? 'library.grid' : 'library.list')}
              title={t(tiles ? 'library.grid' : 'library.list')}
              aria-pressed={grid === tiles}
              onClick={() => void shell.run('settings', '', () => backend.updateSettings({ grid: tiles }))}
            >
              {tiles ? <LayoutGrid size={14} /> : <List size={14} />}
            </button>
          ))}
        </div>
      </Header>
      {!hidden && shell.data.unmanaged.length > 0 && (
        <div className="notice">
          <span>{t('library.unmanaged', { count: shell.data.unmanaged.length })}</span>
          {shell.data.unmanaged.map((path) => (
            <button key={path} className="link" onClick={() => shell.go('add', path)}>
              {path.split(/[\\/]/).pop()}
            </button>
          ))}
        </div>
      )}
      <div className="split">
        <div className="scroll" onKeyDown={onKey}>
          {library.missing && (
            <Empty title={t('missing.title')} text={t('missing.text', { path: library.path })}>
              <div className="button-row">
                <button className="primary" onClick={() => void shell.run('boot', '', backend.bootstrap)}>
                  {t('retry')}
                </button>
                <button onClick={() => shell.go('settings')}>{t('nav.settings')}</button>
              </div>
            </Empty>
          )}
          {all.length === 0 && !library.missing && hidden && (
            <Empty title={t('hidden.emptyTitle')} text={t('hidden.emptyText')} />
          )}
          {all.length === 0 && !library.missing && !hidden && (
            <Empty title={t('library.emptyTitle')} text={t('library.emptyText')}>
              <div className="button-row">
                <button className="primary" onClick={() => shell.go('add')}>
                  {t('nav.add')}
                </button>
                <button onClick={() => shell.go('help', 'tutorials')}>{t('help.tutorials')}</button>
              </div>
            </Empty>
          )}
          {all.length > 0 && apps.length === 0 && <Empty title={t('library.noMatchTitle')} text={t('library.noMatch', { query })} />}
          {groups.map((group) => (
            <section key={group}>
              {group != null && (
                <h2 className="group">
                  {categoryName(group)} <span className="count">{apps.filter((app) => app.category === group).length}</span>
                </h2>
              )}
              <div className={grid ? 'tiles' : undefined}>
                {apps
                  .filter((app) => group == null || app.category === group)
                  .map((app) => (
                    <Item
                      key={app.id}
                      app={app}
                      shell={shell}
                      selected={app.id === selectedId}
                      onSelect={() => setSelectedId(app.id)}
                    />
                  ))}
              </div>
            </section>
          ))}
        </div>
        {selected && <Details key={selected.id} app={selected} shell={shell} />}
      </div>
    </>
  );
}

/** The closest item in the next row, which works for one column and for tiles. */
function below(from: HTMLElement, candidates: HTMLElement[]): HTMLElement | undefined {
  const start = from.getBoundingClientRect();
  const boxes = candidates.map((item) => ({ item, box: item.getBoundingClientRect() }));
  const row = boxes.find(({ box }) => Math.abs(box.top - start.top) > 4)?.box.top;
  return boxes
    .filter(({ box }) => row != null && Math.abs(box.top - row) <= 4)
    .sort((a, b) => Math.abs(a.box.left - start.left) - Math.abs(b.box.left - start.left))[0]?.item;
}

export function launch(shell: Shell, app: AppView) {
  // A double click or the command palette also gets here while the app is being updated.
  if (shell.busy[app.id]) return;
  const done = t('launched', { name: app.name });
  void shell.run(app.id, t('busy.launching'), () => backend.launchApp(app.id), done);
}

interface ItemProps {
  app: AppView;
  shell: Shell;
  selected: boolean;
  onSelect: () => void;
}

function Item({ app, shell, selected, onSelect }: ItemProps) {
  const { grid, statistics } = shell.data.settings;
  const chips = (
    <>
      {!app.executableExists && <span className="chip danger">{t('app.missingExe')}</span>}
      {app.update?.available && (
        <span className="chip accent">{t('app.available', { version: app.update.latestVersion! })}</span>
      )}
    </>
  );
  const play = (
    <button
      className="icon-button"
      aria-label={t('app.launchName', { name: app.name })}
      title={t('app.launch')}
      disabled={!app.executableExists || !!shell.busy[app.id]}
      onClick={() => launch(shell, app)}
    >
      <Play size={14} />
    </button>
  );
  const main = {
    'data-app': app.id,
    'aria-pressed': selected,
    onClick: onSelect,
    onDoubleClick: () => launch(shell, app),
  };
  if (grid) {
    return (
      <div className="tile" data-selected={selected || undefined}>
        <button className="tile-main" {...main}>
          <AppIcon app={app} size={44} />
          <span className="row-name">{app.name}</span>
          <span className="muted mono">{shell.busy[app.id] ?? app.version}</span>
          {chips}
        </button>
        {play}
      </div>
    );
  }
  return (
    <div className="row" data-selected={selected || undefined}>
      <button className="row-main" {...main}>
        <AppIcon app={app} size={22} />
        <span className="row-name">{app.name}</span>
        <span className="muted mono">{app.version}</span>
        {chips}
        <span className="row-meta">
          <span>{shell.busy[app.id] ?? (statistics && relativeTime(app.lastLaunchedAt))}</span>
          <span className="num">{formatBytes(app.storage.totalBytes)}</span>
        </span>
      </button>
      {play}
    </div>
  );
}

function Details({ app, shell }: { app: AppView; shell: Shell }) {
  const { statistics } = shell.data.settings;
  const [dialog, setDialog] = useState<'edit' | 'delete' | null>(null);
  const busy = !!shell.busy[app.id];
  const progress = shell.progress[app.id];
  const source = app.updateSource;
  const releaseUrl = app.update?.releaseUrl ?? (source?.kind === 'github' ? `https://github.com/${source.repo}` : null);
  return (
    <aside className="details scroll" aria-label={app.name}>
      <div className="details-head">
        <AppIcon app={app} size={40} />
        <div>
          <h2>{app.name}</h2>
          {app.description && <p className="muted">{app.description}</p>}
        </div>
      </div>
      <div className="button-row">
        <button className="primary" disabled={busy || !app.executableExists} onClick={() => launch(shell, app)}>
          <Play size={13} /> {t('app.launch')}
        </button>
        {app.update?.available && (
          <button
            disabled={busy}
            onClick={() =>
              void shell.run(app.id, t('busy.updating'), () => backend.installUpdate(app.id), t('updated', { name: app.name }))
            }
          >
            {t('app.updateTo', { version: app.update.latestVersion! })}
          </button>
        )}
      </div>
      {progress && <ProgressBar progress={progress} />}
      <div className="button-row">
        <button className="quiet" onClick={() => setDialog('edit')} disabled={busy}>
          <Pencil size={13} /> {t('app.edit')}
        </button>
        <button
          className="quiet"
          disabled={busy}
          onClick={() =>
            void shell.run(
              app.id,
              t('busy.saving'),
              () => backend.setHidden(app.id, !app.hidden),
              t(app.hidden ? 'app.unhidden' : 'app.hidden', { name: app.name }),
            )
          }
        >
          {app.hidden ? <Eye size={13} /> : <EyeOff size={13} />} {t(app.hidden ? 'app.unhide' : 'app.hide')}
        </button>
        <button className="quiet" onClick={() => void backend.openFolder(app.folderPath).catch(shell.fail)}>
          <FolderOpen size={13} /> {t('app.folder')}
        </button>
        <button className="quiet danger" onClick={() => setDialog('delete')} disabled={busy}>
          <Trash2 size={13} /> {t('app.delete')}
        </button>
      </div>
      <dl>
        <dt>{t('field.version')}</dt>
        <dd className="mono">{app.version}</dd>
        <dt>{t('field.executable')}</dt>
        <dd className="mono">{app.executable}</dd>
        {app.args.length > 0 && (
          <>
            <dt>{t('field.args')}</dt>
            <dd className="mono">{joinArgs(app.args)}</dd>
          </>
        )}
        <dt>{t('nav.updates')}</dt>
        <dd>
          {!source && t('source.none')}
          {source &&
            (releaseUrl ? (
              <button className="link" onClick={() => void backend.openUrl(releaseUrl).catch(shell.fail)}>
                {source.kind === 'github' ? source.repo : t('releasePage')} <ExternalLink size={11} />
              </button>
            ) : (
              t('source.manifest')
            ))}
        </dd>
        {statistics && (
          <>
            <dt>{t('field.launches')}</dt>
            <dd>
              {app.launchCount}
              {app.lastLaunchedAt && ` (${relativeTime(app.lastLaunchedAt)})`}
            </dd>
          </>
        )}
        <dt>{t('field.added')}</dt>
        <dd>{formatDate(app.addedAt)}</dd>
      </dl>
      <h3>{t('storage.stored')}</h3>
      <DataList app={app} shell={shell} />
      {dialog === 'edit' && <EditDialog app={app} shell={shell} onClose={() => setDialog(null)} />}
      {dialog === 'delete' && <DeleteDialog app={app} shell={shell} onClose={() => setDialog(null)} />}
    </aside>
  );
}

function EditDialog({ app, shell, onClose }: { app: AppView; shell: Shell; onClose: () => void }) {
  const [form, setForm] = useState({
    name: app.name,
    description: app.description,
    version: app.version,
    category: app.category,
    icon: app.icon === 'box' ? '' : app.icon,
    color: app.color,
    executable: app.executable,
    args: joinArgs(app.args),
    dataPaths: app.dataPaths.join('\n'),
  });
  const [source, setSource] = useState(draftFrom(app.updateSource));
  const set = (key: keyof typeof form) => (event: { target: { value: string } }) =>
    setForm({ ...form, [key]: event.target.value });
  const save = async () => {
    const patch: UpdateAppInput = {
      ...form,
      args: splitArgs(form.args),
      dataPaths: form.dataPaths.split('\n').filter((line) => line.trim()),
      updateSource: toSource(source),
    };
    if (await shell.run(app.id, t('busy.saving'), () => backend.updateApp(app.id, patch), t('saved'))) onClose();
  };
  return (
    <Dialog title={t('app.editName', { name: app.name })} onClose={onClose}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <div className="form-grid">
          <Field label={t('field.name')}>
            <input required value={form.name} onChange={set('name')} />
          </Field>
          <Field label={t('field.version')}>
            <input required className="mono" value={form.version} onChange={set('version')} />
          </Field>
          <Field label={t('field.category')}>
            <input value={form.category} onChange={set('category')} />
          </Field>
          <div className="form-pair">
            <Field label={t('field.icon')}>
              <input maxLength={2} value={form.icon} onChange={set('icon')} placeholder={app.name[0]} />
            </Field>
            <Field label={t('field.color')}>
              <input type="color" value={form.color} onChange={set('color')} />
            </Field>
          </div>
        </div>
        <Field label={t('field.description')}>
          <input value={form.description} onChange={set('description')} />
        </Field>
        <Field label={t('field.executable')}>
          <input required className="mono" value={form.executable} onChange={set('executable')} />
        </Field>
        <Field label={t('field.args')}>
          <input className="mono" value={form.args} onChange={set('args')} />
        </Field>
        <Field
          label={t('field.data')}
          hint={t('field.dataHint')}
        >
          <textarea className="mono" rows={3} value={form.dataPaths} onChange={set('dataPaths')} />
        </Field>
        <SourceFields draft={source} onChange={setSource} />
        <div className="dialog-actions">
          <button type="button" onClick={onClose}>
            {t('cancel')}
          </button>
          <button className="primary" disabled={!!shell.busy[app.id]}>
            {t('save')}
          </button>
        </div>
      </form>
    </Dialog>
  );
}

function DeleteDialog({ app, shell, onClose }: { app: AppView; shell: Shell; onClose: () => void }) {
  const outside = app.storage.entries.filter((entry) => entry.kind === 'outside');
  const [paths, setPaths] = useState<string[]>([]);
  const remove = async () => {
    const ok = await shell.run(
      app.id,
      t('busy.deleting'),
      () => backend.deleteApp(app.id, paths),
      t('deleted', { name: app.name }),
    );
    if (ok) onClose();
  };
  return (
    <Dialog title={t('delete.title', { name: app.name })} onClose={onClose}>
      <p>{t('delete.text', { size: formatBytes(app.folderBytes) })}</p>
      {outside.length > 0 && (
        <fieldset>
          <legend>{t('delete.outside')}</legend>
          <p className="hint">{t('storage.shared')}</p>
          {outside.map((entry) => (
            <label key={entry.path} className="check">
              <input
                type="checkbox"
                checked={paths.includes(entry.path)}
                onChange={(event) =>
                  setPaths(event.target.checked ? [...paths, entry.path] : paths.filter((p) => p !== entry.path))
                }
              />
              <span className="mono grow">{entry.displayPath}</span>
              <span className="muted num">{formatBytes(entry.bytes)}</span>
            </label>
          ))}
        </fieldset>
      )}
      <div className="dialog-actions">
        <button onClick={onClose}>{t('cancel')}</button>
        <button className="danger-solid" disabled={!!shell.busy[app.id]} onClick={() => void remove()}>
          {t('delete.confirm')}
        </button>
      </div>
    </Dialog>
  );
}
