import { useEffect, useState } from 'react';
import { File, FolderOpen, Search } from 'lucide-react';
import type { ReleasePreview, SourceInspection, UpdateSource } from '../types';
import { backend } from '../lib/backend';
import { formatBytes, formatDate, splitArgs } from '../lib/format';
import { t } from '../lib/i18n';
import { Field, Header, Markdown, ProgressBar, SourceFields, Tabs, draftFrom, toSource, type Shell } from '../ui';

export function Add({ shell, initialPath }: { shell: Shell; initialPath?: string }) {
  const [tab, setTab] = useState<'release' | 'folder'>(initialPath ? 'folder' : 'release');
  return (
    <>
      <Header title={t('nav.add')}>
        <Tabs
          tabs={[
            { id: 'release', label: t('add.release') },
            { id: 'folder', label: t('add.computer') },
          ]}
          value={tab}
          onChange={setTab}
        />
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
    const ok = await shell.run(
      'new',
      t('busy.installing'),
      () => backend.installRelease(name, source(filter)),
      t('installed', { name }),
    );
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
          label={t('releasePage')}
          hint={t('add.urlHint')}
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
              <Search size={13} /> {t(looking ? 'add.looking' : 'add.look')}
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
          {t('prereleases')}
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
          {preview.publishedAt && <p className="muted">{t('released', { date: formatDate(preview.publishedAt) })}</p>}
          <Field label={t('field.name')}>
            <input required value={name} onChange={(event) => setName(event.target.value)} />
          </Field>
          <Field
            label={t('add.file')}
            hint={preview.selected ? undefined : t('add.noMatch')}
          >
            <select required value={asset} onChange={(event) => setAsset(event.target.value)}>
              <option value="" disabled>
                {t(preview.assets.length ? 'add.chooseFile' : 'add.noFiles')}
              </option>
              {preview.assets.map((item) => (
                <option key={item.name} value={item.name}>
                  {item.name}
                  {item.size != null && ` (${formatBytes(item.size)})`}
                  {item.name === preview.selected && ` · ${t('add.suggested')}`}
                </option>
              ))}
            </select>
          </Field>
          {preview.notes && (
            <details>
              <summary>{t('releaseNotes')}</summary>
              <Markdown text={preview.notes} />
            </details>
          )}
          {shell.progress.new && <ProgressBar progress={shell.progress.new} />}
          <div className="dialog-actions">
            <button className="primary" disabled={installing || !asset}>
              {installing ? shell.busy.new : t('add.install')}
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
        <span className="field-label">{t('add.portable')}</span>
        <span className="input-row">
          <button
            className={found ? '' : 'primary'}
            onClick={() => void backend.pick('folder', t('add.pickFolder')).then(inspect, shell.fail)}
          >
            <FolderOpen size={13} /> {t('add.pickFolder')}
          </button>
          <button onClick={() => void backend.pick('file', t('add.pickFile')).then(inspect, shell.fail)}>
            <File size={13} /> {t('add.pickFile')}
          </button>
        </span>
        <span className="hint">{t('add.pickHint')}</span>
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

  if (found.alreadyManaged) return <p className="card">{t('add.managed')}</p>;
  const add = async () => {
    const ok = await shell.run(
      'new',
      t('busy.adding'),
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
      t('added', { name: form.name }),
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
        {t(found.inLibrary ? 'add.inPlace' : 'add.copied')}
      </p>
      <div className="form-grid">
        <Field label={t('field.name')}>
          <input required value={form.name} onChange={set('name')} />
        </Field>
        <Field label={t('field.version')}>
          <input required className="mono" value={form.version} onChange={set('version')} />
        </Field>
      </div>
      <Field label={t('field.executable')}>
        <select required value={form.executable} onChange={set('executable')}>
          {found.executables.length === 0 && <option value="">{t('add.noExe')}</option>}
          {found.executables.map((exe) => (
            <option key={exe.path} value={exe.path}>
              {exe.path} ({formatBytes(exe.sizeBytes)})
            </option>
          ))}
        </select>
      </Field>
      <div className="form-grid">
        <Field label={t('field.category')}>
          <input value={form.category} onChange={set('category')} placeholder={t('category.other')} />
        </Field>
        <Field label={t('field.args')}>
          <input className="mono" value={form.args} onChange={set('args')} />
        </Field>
      </div>
      <fieldset>
        <legend>{t('add.dataInside')}</legend>
        <p className="hint">{t('add.dataKept')}</p>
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
            <span className="muted num">{item.exists ? formatBytes(item.bytes) : t('add.dataNew')}</span>
          </label>
        ))}
      </fieldset>
      <fieldset>
        <legend>{t('add.dataOutside')}</legend>
        {outside.length === 0 && <p className="hint">{t('add.outsideNone')}</p>}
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
          {shell.busy.new ?? t('add.submit')}
        </button>
      </div>
    </form>
  );
}
