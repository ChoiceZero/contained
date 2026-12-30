import { useEffect, useState } from 'react';
import { File, FolderOpen, Search } from 'lucide-react';
import type { ReleasePreview, SourceInspection, UpdateSource } from '../types';
import { backend } from '../lib/backend';
import { formatBytes, formatDate, splitArgs } from '../lib/format';
import { Field, Header, ProgressBar, SourceFields, draftFrom, toSource, type Shell } from '../ui';

export function Add({ shell, initialPath }: { shell: Shell; initialPath?: string }) {
  const [tab, setTab] = useState<'release' | 'folder'>(initialPath ? 'folder' : 'release');
  return (
    <>
      <Header title="Add app">
        <div className="tabs" role="tablist">
          <button role="tab" aria-selected={tab === 'release'} onClick={() => setTab('release')}>
            From a release
          </button>
          <button role="tab" aria-selected={tab === 'folder'} onClick={() => setTab('folder')}>
            From this computer
          </button>
        </div>
      </Header>
      <div className="scroll page narrow">
        {tab === 'release' ? <FromRelease shell={shell} /> : <FromFolder shell={shell} initialPath={initialPath} />}
      </div>
    </>
  );
}

function FromRelease({ shell }: { shell: Shell }) {
  const [url, setUrl] = useState('');
  const [prerelease, setPrerelease] = useState(false);
  const [preview, setPreview] = useState<ReleasePreview | null>(null);
  const [asset, setAsset] = useState('');
  const [name, setName] = useState('');
  const [looking, setLooking] = useState(false);
  const installing = !!shell.busy.new;

  const source = (filter: string | null): UpdateSource =>
    // Anything that is not a GitHub address or owner/repo is a manifest.
    /^https?:\/\/(?!(www\.)?github\.com\/)/i.test(url.trim())
      ? { kind: 'manifest', url }
      : { kind: 'github', repo: url, asset: filter, prerelease };

  const look = async () => {
    setLooking(true);
    setPreview(null);
    try {
      const found = await backend.previewRelease(source(null));
      setPreview(found);
      setAsset(found.selected ?? '');
      setName(found.name);
    } catch (error) {
      shell.fail(error);
    } finally {
      setLooking(false);
    }
  };
  const install = async () => {
    // Only pin a filter when the automatic choice was overridden.
    const filter = asset === preview?.selected ? null : (preview?.assets.find((a) => a.name === asset)?.filter ?? null);
    const ok = await shell.run('new', 'Installing', () => backend.installRelease(name, source(filter)), `Installed ${name}`);
    if (ok) shell.go('library');
  };

  return (
    <>
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void look();
        }}
      >
        <Field
          label="Release page"
          hint="A GitHub repository, or a link to a JSON manifest with version, url and sha256."
        >
          <span className="input-row">
            <input
              autoFocus
              required
              disabled={looking}
              value={url}
              onChange={(event) => {
                setUrl(event.target.value);
                setPreview(null);
              }}
              placeholder="https://github.com/owner/repo"
            />
            <button className={preview ? '' : 'primary'} disabled={looking || installing}>
              <Search size={13} /> {looking ? 'Looking' : 'Look up'}
            </button>
          </span>
        </Field>
        <label className="check">
          <input
            type="checkbox"
            disabled={looking}
            checked={prerelease}
            onChange={(event) => {
              setPrerelease(event.target.checked);
              setPreview(null);
            }}
          />
          Include prereleases
        </label>
      </form>
      {preview && (
        <form
          className="card"
          onSubmit={(event) => {
            event.preventDefault();
            void install();
          }}
        >
          <h2>
            {preview.name} <span className="mono muted">{preview.version}</span>
          </h2>
          {preview.publishedAt && <p className="muted">Released {formatDate(preview.publishedAt)}</p>}
          <Field label="Name">
            <input required value={name} onChange={(event) => setName(event.target.value)} />
          </Field>
          <Field
            label="File"
            hint={preview.selected ? undefined : 'No file clearly matches this system. Check before you install.'}
          >
            <select required value={asset} onChange={(event) => setAsset(event.target.value)}>
              <option value="" disabled>
                {preview.assets.length ? 'Choose a file' : 'This release has no portable files'}
              </option>
              {preview.assets.map((item) => (
                <option key={item.name} value={item.name}>
                  {item.name}
                  {item.size != null && ` (${formatBytes(item.size)})`}
                  {item.name === preview.selected && ' · suggested'}
                </option>
              ))}
            </select>
          </Field>
          {preview.notes && (
            <details>
              <summary>Release notes</summary>
              <pre>{preview.notes}</pre>
            </details>
          )}
          {shell.progress.new && <ProgressBar progress={shell.progress.new} />}
          <div className="dialog-actions">
            <button className="primary" disabled={installing || !asset}>
              {installing ? 'Installing' : 'Install'}
            </button>
          </div>
        </form>
      )}
    </>
  );
}

function FromFolder({ shell, initialPath }: { shell: Shell; initialPath?: string }) {
  const [found, setFound] = useState<SourceInspection | null>(null);
  const inspect = async (path: string | null | void) => {
    if (path) await backend.inspectSource(path).then(setFound, shell.fail);
  };
  useEffect(() => {
    void inspect(initialPath);
  }, [initialPath]);
  return (
    <>
      <div className="field">
        <span className="field-label">Portable app</span>
        <span className="input-row">
          <button
            className={found ? '' : 'primary'}
            onClick={() => void backend.pick('folder', 'Choose app folder').then(inspect, shell.fail)}
          >
            <FolderOpen size={13} /> Choose folder
          </button>
          <button onClick={() => void backend.pick('file', 'Choose executable').then(inspect, shell.fail)}>
            <File size={13} /> Choose executable
          </button>
        </span>
        <span className="hint">Pick the app’s folder, or a single AppImage. Other files bring their whole folder.</span>
      </div>
      {found && <Setup key={found.sourceDir} found={found} shell={shell} />}
    </>
  );
}

function Setup({ found, shell }: { found: SourceInspection; shell: Shell }) {
  const [form, setForm] = useState({
    name: found.name,
    version: found.version,
    category: '',
    executable: found.suggestedExecutable ?? '',
    args: '',
  });
  const [dataPaths, setDataPaths] = useState(found.inFolderData.map((item) => item.path));
  const [source, setSource] = useState(draftFrom(null));
  const set = (key: keyof typeof form) => (event: { target: { value: string } }) =>
    setForm({ ...form, [key]: event.target.value });
  const outside = found.externalData.filter((item) => item.exists);

  if (found.alreadyManaged) return <p className="card">This folder is already in a Contained library.</p>;
  const add = async () => {
    const ok = await shell.run(
      'new',
      'Adding',
      () =>
        backend.addApp({
          ...form,
          sourceDir: found.sourceDir,
          description: '',
          icon: '',
          color: '#5e6ad2',
          args: splitArgs(form.args),
          dataPaths,
          updateSource: toSource(source),
        }),
      `Added ${form.name}`,
    );
    if (ok) shell.go('library');
  };
  return (
    <form
      className="card"
      onSubmit={(event) => {
        event.preventDefault();
        void add();
      }}
    >
      <p className="muted">
        <span className="mono">{found.sourceDir}</span>, {formatBytes(found.totalBytes)}.{' '}
        {found.inLibrary ? 'Already in your library folder, so it stays where it is.' : 'Copied into your library. The original stays.'}
      </p>
      <div className="form-grid">
        <Field label="Name">
          <input required value={form.name} onChange={set('name')} />
        </Field>
        <Field label="Version">
          <input required className="mono" value={form.version} onChange={set('version')} />
        </Field>
      </div>
      <Field label="Executable">
        <select required value={form.executable} onChange={set('executable')}>
          {found.executables.length === 0 && <option value="">No executable found</option>}
          {found.executables.map((exe) => (
            <option key={exe.path} value={exe.path}>
              {exe.path} ({formatBytes(exe.sizeBytes)})
            </option>
          ))}
        </select>
      </Field>
      <div className="form-grid">
        <Field label="Category">
          <input value={form.category} onChange={set('category')} placeholder="Other" />
        </Field>
        <Field label="Launch arguments">
          <input className="mono" value={form.args} onChange={set('args')} />
        </Field>
      </div>
      <fieldset>
        <legend>App data in the folder</legend>
        <p className="hint">Kept through every update.</p>
        {found.inFolderData.map((item) => (
          <label key={item.path} className="check">
            <input
              type="checkbox"
              checked={dataPaths.includes(item.path)}
              onChange={(event) =>
                setDataPaths(event.target.checked ? [...dataPaths, item.path] : dataPaths.filter((p) => p !== item.path))
              }
            />
            <span className="mono grow">{item.path}</span>
            <span className="muted num">{item.exists ? formatBytes(item.bytes) : 'Not created yet'}</span>
          </label>
        ))}
      </fieldset>
      <fieldset>
        <legend>App data outside the folder</legend>
        {outside.length === 0 && <p className="hint">None found. Contained keeps checking after you add the app.</p>}
        {outside.map((item) => (
          <div key={item.path} className="check">
            <span className="mono grow">{item.displayPath}</span>
            <span className="muted num">{formatBytes(item.bytes)}</span>
          </div>
        ))}
      </fieldset>
      <SourceFields draft={source} onChange={setSource} />
      <div className="dialog-actions">
        <button className="primary" disabled={!!shell.busy.new || !form.executable}>
          {shell.busy.new ?? 'Add to library'}
        </button>
      </div>
    </form>
  );
}
