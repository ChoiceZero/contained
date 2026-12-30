import { ExternalLink, RefreshCw } from 'lucide-react';
import { backend } from '../lib/backend';
import { formatBytes, formatDate, relativeTime } from '../lib/format';
import { t, translateMessage } from '../lib/i18n';
import { AppIcon, Empty, Header, Markdown, ProgressBar, type Shell } from '../ui';

export function Updates({ shell }: { shell: Shell }) {
  const { apps } = shell.data;
  const tracked = apps.filter((app) => app.updateSource);
  const ready = tracked.filter((app) => app.update?.available);
  const rest = tracked.filter((app) => !app.update?.available);
  const lastCheck = tracked.map((app) => app.update?.checkedAt ?? '').sort().pop();
  const update = (id: string, name: string) =>
    shell.run(id, t('busy.updating'), () => backend.installUpdate(id), t('updated', { name }));

  return (
    <>
      <Header title={t('nav.updates')} count={ready.length}>
        {lastCheck && <span className="muted">{t('updates.checked', { time: relativeTime(lastCheck) })}</span>}
        <button
          disabled={!!shell.busy.check || tracked.length === 0}
          onClick={() => void shell.run('check', t('busy.checking'), () => backend.checkUpdates(null))}
        >
          <RefreshCw size={13} /> {t('updates.check')}
        </button>
        {ready.length > 1 && (
          <button
            className="primary"
            disabled={ready.some((app) => shell.busy[app.id])}
            onClick={async () => {
              for (const app of ready) await update(app.id, app.name);
            }}
          >
            {t('updates.all')}
          </button>
        )}
      </Header>
      <div className="scroll page">
        {tracked.length === 0 && (
          <Empty
            title={t('updates.noneTitle')}
            text={t('updates.noneText')}
          />
        )}
        {tracked.length > 0 && ready.length === 0 && (
          <Empty title={t('updates.doneTitle')} text={t('updates.doneText', { count: tracked.length })} />
        )}
        {ready.map((app) => {
          const check = app.update!;
          return (
            <article key={app.id} className="update">
              <div className="update-head">
                <AppIcon app={app} size={28} />
                <div className="grow">
                  <h2>{app.name}</h2>
                  <span className="muted">
                    {[
                      t('updates.fromTo', { from: app.version, to: check.latestVersion! }),
                      check.publishedAt && t('released', { date: formatDate(check.publishedAt) }),
                      check.assetSize != null && formatBytes(check.assetSize),
                    ]
                      .filter(Boolean)
                      .join(', ')}
                  </span>
                </div>
                {check.prerelease && <span className="chip">{t('prerelease')}</span>}
                <button
                  className="primary"
                  disabled={!!shell.busy[app.id]}
                  onClick={() => void update(app.id, app.name)}
                >
                  {shell.busy[app.id] ?? t('update')}
                </button>
              </div>
              {shell.progress[app.id] && <ProgressBar progress={shell.progress[app.id]} />}
              {check.notes && (
                <details>
                  <summary>{t('releaseNotes')}</summary>
                  <Markdown text={check.notes} />
                </details>
              )}
              {check.releaseUrl && (
                <button className="link" onClick={() => void backend.openUrl(check.releaseUrl!).catch(shell.fail)}>
                  {t('releasePage')} <ExternalLink size={11} />
                </button>
              )}
            </article>
          );
        })}
        {rest.length > 0 && <h2 className="group">{t('updates.others')}</h2>}
        {rest.map((app) => (
          <div key={app.id} className="row static">
            <AppIcon app={app} size={22} />
            <span className="row-name">{app.name}</span>
            <span className="muted mono">{app.version}</span>
            <span className={app.update?.error ? 'row-meta wrap danger' : 'row-meta'}>
              {app.update?.error
                ? translateMessage(app.update.error)
                : t(app.update ? 'updates.upToDate' : 'updates.notChecked')}
            </span>
          </div>
        ))}
      </div>
    </>
  );
}
