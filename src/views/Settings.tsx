import { useState } from 'react';
import type { ImportReport, SettingsPatch } from '../types';
import { backend } from '../lib/backend';
import { LANGUAGES, t } from '../lib/i18n';
import { ACCENT_SWATCHES, THEMES } from '../lib/themes';
import { Dialog, Header, Toggle, type Shell } from '../ui';

const save = (shell: Shell, patch: SettingsPatch, done?: string) =>
  void shell.run('settings', t('busy.saving'), () => backend.updateSettings(patch), done);

export function Settings({ shell }: { shell: Shell }) {
  return (
    <>
      <Header title={t('nav.settings')} />
      <div className="scroll page narrow">
        <AppearanceSettings shell={shell} />
        <h2 className="group">{t('nav.library')}</h2>
        <LibraryFolder shell={shell} />
        <BehaviorSettings shell={shell} />
        <h2 className="group">{t('data.title')}</h2>
        <DataSettings shell={shell} />
      </div>
    </>
  );
}

export function AppearanceSettings({ shell }: { shell: Shell }) {
  const { settings } = shell.data;
  return (
    <>
      <label className="setting">
        <h3>{t('settings.language')}</h3>
        <select
          className="fit"
          value={settings.language ?? ''}
          onChange={(event) => save(shell, { language: event.target.value })}
        >
          <option value="">{t('settings.system')}</option>
          {LANGUAGES.map((language) => (
            <option key={language.id} value={language.id}>
              {language.name}
            </option>
          ))}
        </select>
      </label>
      <h2 className="group">{t('settings.theme')}</h2>
      <div className="themes" role="radiogroup" aria-label={t('settings.theme')}>
        {THEMES.map((theme) => (
          <button
            key={theme.id}
            role="radio"
            aria-checked={settings.theme === theme.id}
            className="theme"
            onClick={() => save(shell, { theme: theme.id })}
          >
            <span className="theme-preview" style={{ background: theme.swatch[0] }}>
              <i style={{ background: theme.swatch[2] }} />
              <i style={{ background: theme.swatch[1] }} />
            </span>
            {theme.name}
          </button>
        ))}
      </div>
      <div className="setting">
        <div>
          <h3>{t('settings.accent')}</h3>
          <p className="muted">{t('settings.accentHint')}</p>
        </div>
        <div className="swatches">
          {ACCENT_SWATCHES.map((swatch) => (
            <button
              key={swatch.value}
              className="swatch"
              aria-label={t(swatch.name)}
              title={t(swatch.name)}
              aria-pressed={settings.accent === swatch.value}
              style={{ background: swatch.value }}
              onClick={() => save(shell, { accent: swatch.value })}
            />
          ))}
          <input
            type="color"
            aria-label={t('settings.accentCustom')}
            title={t('settings.accentCustom')}
            key={settings.accent}
            defaultValue={settings.accent ?? '#6e6ade'}
            onBlur={(event) =>
              event.target.value !== (settings.accent ?? '#6e6ade') && save(shell, { accent: event.target.value })
            }
          />
          <button className="quiet" disabled={!settings.accent} onClick={() => save(shell, { accent: '' })}>
            {t('settings.accentReset')}
          </button>
        </div>
      </div>
    </>
  );
}

export function LibraryFolder({ shell }: { shell: Shell }) {
  const { library } = shell.data;
  const choose = async () => {
    const path = await backend.pick('folder', t('settings.folder')).catch(shell.fail);
    if (path) save(shell, { libraryDir: path }, t('settings.folderChanged'));
  };
  return (
    <div className="setting">
      <div>
        <h3>{t('settings.folder')}</h3>
        <p className="mono muted">{library.path}</p>
        <p className="muted">{t('settings.folderHint')}</p>
      </div>
      <div className="button-row">
        <button className="quiet" onClick={() => void backend.openFolder(library.path).catch(shell.fail)}>
          {t('open')}
        </button>
        <button onClick={() => void choose()}>{t('settings.change')}</button>
      </div>
    </div>
  );
}

export function BehaviorSettings({ shell }: { shell: Shell }) {
  const { settings } = shell.data;
  return (
    <>
      <Toggle
        label={t('settings.autoCheck')}
        hint={t('settings.autoCheckHint')}
        checked={settings.autoCheckUpdates}
        onChange={(autoCheckUpdates) => save(shell, { autoCheckUpdates })}
      />
      <Toggle
        label={t('settings.statistics')}
        hint={t('settings.statisticsHint')}
        checked={settings.statistics}
        onChange={(statistics) => save(shell, { statistics })}
      />
    </>
  );
}

function DataSettings({ shell }: { shell: Shell }) {
  const [dialog, setDialog] = useState<'history' | 'reset' | null>(null);
  const [file, setFile] = useState<string | null>(null);
  const [report, setReport] = useState<(ImportReport & { file: string }) | null>(null);

  const exportBackup = async () => {
    const path = await backend.saveBackup().catch(shell.fail);
    if (!path) return;
    const store = () => backend.exportBackup(path).then(backend.bootstrap);
    void shell.run('data', t('busy.saving'), store, t('data.exported'));
  };
  const row = (title: string, hint: string, button: string, onClick: () => void) => (
    <div className="setting">
      <div>
        <h3>{title}</h3>
        <p className="muted">{hint}</p>
      </div>
      <button disabled={!!shell.busy.data} onClick={onClick}>
        {button}
      </button>
    </div>
  );
  const close = () => setDialog(null);
  const confirm = async () => {
    const action = dialog === 'reset' ? backend.reset : backend.clearHistory;
    const done = t(dialog === 'reset' ? 'data.resetDone' : 'data.historyDone');
    if (await shell.run('data', t('busy.clearing'), action, done)) close();
  };

  return (
    <>
      {row(t('data.export'), t('data.exportHint'), t('data.exportButton'), () => void exportBackup())}
      {row(t('data.import'), t('data.importHint'), t('data.importButton'), () =>
        void backend.pickBackup().then(setFile, shell.fail),
      )}
      {row(t('data.history'), t('data.historyHint'), t('clear'), () => setDialog('history'))}
      {row(t('data.setup'), t('data.setupHint'), t('open'), () => save(shell, { setupDone: false }))}
      {row(t('data.reset'), t('data.resetHint'), t('data.resetButton'), () => setDialog('reset'))}

      {dialog && (
        <Dialog title={t(dialog === 'reset' ? 'data.resetTitle' : 'data.historyTitle')} onClose={close}>
          <p>{t(dialog === 'reset' ? 'data.resetText' : 'data.historyText')}</p>
          <div className="dialog-actions">
            {dialog === 'reset' && (
              <button className="first" disabled={!!shell.busy.data} onClick={() => void exportBackup()}>
                {t('data.exportFirst')}
              </button>
            )}
            <button onClick={close}>{t('cancel')}</button>
            <button className="danger-solid" disabled={!!shell.busy.data} onClick={() => void confirm()}>
              {t(dialog === 'reset' ? 'data.resetButton' : 'data.historyButton')}
            </button>
          </div>
        </Dialog>
      )}
      {file && (
        <ImportDialog
          shell={shell}
          file={file}
          onClose={() => setFile(null)}
          onDone={(result) => {
            setFile(null);
            setReport({ ...result, file });
          }}
        />
      )}
      {report && (
        <ReportDialog
          shell={shell}
          report={report}
          onClose={() => setReport(null)}
          onRetry={(result) => setReport({ ...result, file: report.file })}
        />
      )}
    </>
  );
}

function ImportDialog({
  shell,
  file,
  onClose,
  onDone,
}: {
  shell: Shell;
  file: string;
  onClose: () => void;
  onDone: (report: ImportReport) => void;
}) {
  const [replace, setReplace] = useState(false);
  const run = async () => {
    let report: ImportReport | undefined;
    const ok = await shell.run('data', t('data.importing'), async () => {
      report = await backend.importBackup(file, replace);
      return backend.bootstrap();
    });
    if (ok && report) onDone(report);
  };
  return (
    <Dialog title={t('data.importTitle')} onClose={onClose}>
      <p>{t('data.importTrust')}</p>
      <fieldset>
        {[false, true].map((value) => (
          <label key={String(value)} className="check top">
            <input type="radio" name="mode" checked={replace === value} onChange={() => setReplace(value)} />
            <span>
              {t(value ? 'data.replace' : 'data.merge')}
              <span className="hint">{t(value ? 'data.replaceHint' : 'data.mergeHint')}</span>
            </span>
          </label>
        ))}
      </fieldset>
      <div className="dialog-actions">
        <button onClick={onClose}>{t('cancel')}</button>
        <button className="primary" disabled={!!shell.busy.data} onClick={() => void run()}>
          {t('data.importButton')}
        </button>
      </div>
    </Dialog>
  );
}

function ReportDialog({
  shell,
  report,
  onClose,
  onRetry,
}: {
  shell: Shell;
  report: ImportReport & { file: string };
  onClose: () => void;
  onRetry: (report: ImportReport) => void;
}) {
  const installable = report.missing.filter((app) => app.updateSource);
  const installAll = async () => {
    onClose();
    const done = new Set<string>();
    // Busy with 'data' as a whole, so nobody clears the history that comes back with each app.
    await shell.run('data', t('data.importing'), async () => {
      for (const app of installable) {
        const reinstall = async () => {
          await backend.reinstall(report.file, app.id);
          done.add(app.id); // Installed, even if the refresh below fails.
          return backend.bootstrap();
        };
        await shell.run('new', t('busy.installing'), reinstall, t('installed', { name: app.name }));
      }
      return backend.bootstrap();
    });
    if (done.size < installable.length) {
      onRetry({ ...report, missing: report.missing.filter((app) => !done.has(app.id)) });
    } else shell.go('library');
  };
  return (
    <Dialog title={t('data.imported')} onClose={onClose}>
      <p>{t('data.restored', { count: report.restored })}</p>
      {report.missing.length > 0 && (
        <>
          <p>{t('data.missing', { count: report.missing.length })}</p>
          <ul className="plain">
            {report.missing.map((app) => (
              <li key={app.id}>
                {app.name} {!app.updateSource && <span className="muted">({t('source.none')})</span>}
              </li>
            ))}
          </ul>
        </>
      )}
      <div className="dialog-actions">
        <button onClick={onClose}>{t('close')}</button>
        {installable.length > 0 && (
          <button className="primary" onClick={() => void installAll()}>
            {t('data.installMissing', { count: installable.length })}
          </button>
        )}
      </div>
    </Dialog>
  );
}
