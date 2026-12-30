import { useState, type KeyboardEvent } from 'react';
import { ExternalLink, Eye, EyeOff, FolderOpen, Pencil, Play, Trash2 } from 'lucide-react';
import type { AppView, UpdateAppInput } from '../types';
import { backend } from '../lib/backend';
import { formatBytes, formatDate, joinArgs, plural, relativeTime, splitArgs } from '../lib/format';
import { AppIcon, Dialog, Empty, Field, Header, ProgressBar, SourceFields, draftFrom, toSource, type Shell } from '../ui';
import { DataList } from './Storage';

export function Library({ shell, hidden, initial }: { shell: Shell; hidden: boolean; initial?: string }) {
  const [query, setQuery] = useState('');
  const [selectedId, setSelectedId] = useState(initial);
  const all = shell.data.apps.filter((app) => app.hidden === hidden);
  const needle = query.trim().toLowerCase();
  const apps = all.filter((app) => `${app.name} ${app.category}`.toLowerCase().includes(needle));
  const groups = [...new Set(apps.map((app) => app.category))].sort();
  const selected = apps.find((app) => app.id === selectedId);

  const onKey = (event: KeyboardEvent<HTMLElement>) => {
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (!step) return;
    const rows = [...event.currentTarget.querySelectorAll<HTMLElement>('.row-main')];
    const next = rows[rows.indexOf(document.activeElement as HTMLElement) + step];
    if (!next) return;
    event.preventDefault();
    next.focus();
    next.click();
  };

  return (
    <>
      <Header title={hidden ? 'Hidden' : 'Library'} count={all.length}>
        <input
          type="search"
          aria-label="Filter apps"
          placeholder="Filter"
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
      </Header>
      {!hidden && shell.data.unmanaged.length > 0 && (
        <div className="notice">
          <span>{plural(shell.data.unmanaged.length, 'folder')} in your library not set up yet:</span>
          {shell.data.unmanaged.map((path) => (
            <button key={path} className="link" onClick={() => shell.go('add', path)}>
              {path.split(/[\\/]/).pop()}
            </button>
          ))}
        </div>
      )}
      <div className="split">
        <div className="scroll" onKeyDown={onKey}>
          {all.length === 0 &&
            (hidden ? (
              <Empty title="Nothing hidden" text="Apps you hide leave the library but stay installed." />
            ) : (
              <Empty title="No apps yet" text="Install one from a release page, or add a folder you already have.">
                <button className="primary" onClick={() => shell.go('add')}>
                  Add app
                </button>
              </Empty>
            ))}
          {all.length > 0 && apps.length === 0 && <Empty title="No match" text={`No app matches “${query}”.`} />}
          {groups.map((group) => (
            <section key={group}>
              <h2 className="group">
                {group} <span className="count">{apps.filter((app) => app.category === group).length}</span>
              </h2>
              {apps
                .filter((app) => app.category === group)
                .map((app) => (
                  <Row
                    key={app.id}
                    app={app}
                    shell={shell}
                    selected={app.id === selectedId}
                    onSelect={() => setSelectedId(app.id)}
                  />
                ))}
            </section>
          ))}
        </div>
        {selected && <Details key={selected.id} app={selected} shell={shell} />}
      </div>
    </>
  );
}

function launch(shell: Shell, app: AppView) {
  void shell.run(app.id, 'Launching', () => backend.launchApp(app.id), `Launched ${app.name}`);
}

function Row({ app, shell, selected, onSelect }: { app: AppView; shell: Shell; selected: boolean; onSelect: () => void }) {
  return (
    <div className="row" data-selected={selected || undefined}>
      <button className="row-main" aria-pressed={selected} onClick={onSelect} onDoubleClick={() => launch(shell, app)}>
        <AppIcon app={app} size={22} />
        <span className="row-name">{app.name}</span>
        <span className="muted mono">{app.version}</span>
        {!app.executableExists && <span className="chip danger">Executable missing</span>}
        {app.update?.available && <span className="chip accent">{app.update.latestVersion} available</span>}
        <span className="row-meta">
          <span>{shell.busy[app.id] ?? relativeTime(app.lastLaunchedAt)}</span>
          <span className="num">{formatBytes(app.storage.totalBytes)}</span>
        </span>
      </button>
      <button
        className="icon-button"
        aria-label={`Launch ${app.name}`}
        title="Launch"
        disabled={!app.executableExists || !!shell.busy[app.id]}
        onClick={() => launch(shell, app)}
      >
        <Play size={14} />
      </button>
    </div>
  );
}

function Details({ app, shell }: { app: AppView; shell: Shell }) {
  const [dialog, setDialog] = useState<'edit' | 'delete' | null>(null);
  const busy = !!shell.busy[app.id];
  const progress = shell.progress[app.id];
  const source = app.updateSource;
  const releaseUrl = app.update?.releaseUrl ?? (source?.kind === 'github' ? `https://github.com/${source.repo}` : null);
  return (
    <aside className="details scroll" aria-label={`${app.name} details`}>
      <div className="details-head">
        <AppIcon app={app} size={40} />
        <div>
          <h2>{app.name}</h2>
          {app.description && <p className="muted">{app.description}</p>}
        </div>
      </div>
      <div className="button-row">
        <button className="primary" disabled={busy || !app.executableExists} onClick={() => launch(shell, app)}>
          <Play size={13} /> Launch
        </button>
        {app.update?.available && (
          <button
            disabled={busy}
            onClick={() =>
              void shell.run(app.id, 'Updating', () => backend.installUpdate(app.id), `Updated ${app.name}`)
            }
          >
            Update to {app.update.latestVersion}
          </button>
        )}
      </div>
      {progress && <ProgressBar progress={progress} />}
      <div className="button-row">
        <button className="quiet" onClick={() => setDialog('edit')} disabled={busy}>
          <Pencil size={13} /> Edit
        </button>
        <button
          className="quiet"
          disabled={busy}
          onClick={() =>
            void shell.run(
              app.id,
              'Saving',
              () => backend.setHidden(app.id, !app.hidden),
              `${app.name} ${app.hidden ? 'is back in the library' : 'hidden'}`,
            )
          }
        >
          {app.hidden ? <Eye size={13} /> : <EyeOff size={13} />} {app.hidden ? 'Unhide' : 'Hide'}
        </button>
        <button className="quiet" onClick={() => void backend.openFolder(app.folderPath).catch(shell.fail)}>
          <FolderOpen size={13} /> Folder
        </button>
        <button className="quiet danger" onClick={() => setDialog('delete')} disabled={busy}>
          <Trash2 size={13} /> Delete
        </button>
      </div>
      <dl>
        <dt>Version</dt>
        <dd className="mono">{app.version}</dd>
        <dt>Executable</dt>
        <dd className="mono">{app.executable}</dd>
        {app.args.length > 0 && (
          <>
            <dt>Arguments</dt>
            <dd className="mono">{joinArgs(app.args)}</dd>
          </>
        )}
        <dt>Updates</dt>
        <dd>
          {!source && 'No source'}
          {source &&
            (releaseUrl ? (
              <button className="link" onClick={() => void backend.openUrl(releaseUrl).catch(shell.fail)}>
                {source.kind === 'github' ? source.repo : 'Release page'} <ExternalLink size={11} />
              </button>
            ) : (
              'JSON manifest'
            ))}
        </dd>
        <dt>Launched</dt>
        <dd>
          {plural(app.launchCount, 'time')}, {relativeTime(app.lastLaunchedAt).toLowerCase()}
        </dd>
        <dt>Added</dt>
        <dd>{formatDate(app.addedAt)}</dd>
      </dl>
      <h3>Stored data</h3>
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
    if (await shell.run(app.id, 'Saving', () => backend.updateApp(app.id, patch), 'Saved')) onClose();
  };
  return (
    <Dialog title={`Edit ${app.name}`} onClose={onClose}>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <div className="form-grid">
          <Field label="Name">
            <input required value={form.name} onChange={set('name')} />
          </Field>
          <Field label="Version">
            <input required className="mono" value={form.version} onChange={set('version')} />
          </Field>
          <Field label="Category">
            <input value={form.category} onChange={set('category')} />
          </Field>
          <div className="form-pair">
            <Field label="Icon">
              <input maxLength={2} value={form.icon} onChange={set('icon')} placeholder={app.name[0]} />
            </Field>
            <Field label="Color">
              <input type="color" value={form.color} onChange={set('color')} />
            </Field>
          </div>
        </div>
        <Field label="Description">
          <input value={form.description} onChange={set('description')} />
        </Field>
        <Field label="Executable">
          <input required className="mono" value={form.executable} onChange={set('executable')} />
        </Field>
        <Field label="Launch arguments">
          <input className="mono" value={form.args} onChange={set('args')} />
        </Field>
        <Field
          label="Data inside the app folder"
          hint="One file or folder per line. Updates always keep these, even when a release ships its own copy."
        >
          <textarea className="mono" rows={3} value={form.dataPaths} onChange={set('dataPaths')} />
        </Field>
        <SourceFields draft={source} onChange={setSource} />
        <div className="dialog-actions">
          <button type="button" onClick={onClose}>
            Cancel
          </button>
          <button className="primary" disabled={!!shell.busy[app.id]}>
            Save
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
    const ok = await shell.run(app.id, 'Deleting', () => backend.deleteApp(app.id, paths), `Deleted ${app.name}`);
    if (ok) onClose();
  };
  return (
    <Dialog title={`Delete ${app.name}?`} onClose={onClose}>
      <p>
        This permanently deletes the app folder and everything in it, {formatBytes(app.folderBytes)} in total. It
        does not go to the trash.
      </p>
      {outside.length > 0 && (
        <fieldset>
          <legend>Also delete data outside the folder</legend>
          <p className="hint">Matched by name. A regular install of the same app may use these too.</p>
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
        <button onClick={onClose}>Cancel</button>
        <button className="danger-solid" disabled={!!shell.busy[app.id]} onClick={() => void remove()}>
          Delete app
        </button>
      </div>
    </Dialog>
  );
}
