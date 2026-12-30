import { ExternalLink, RefreshCw } from 'lucide-react';
import { backend } from '../lib/backend';
import { formatBytes, formatDate, plural, relativeTime } from '../lib/format';
import { AppIcon, Empty, Header, ProgressBar, type Shell } from '../ui';

export function Updates({ shell }: { shell: Shell }) {
  const { apps } = shell.data;
  const tracked = apps.filter((app) => app.updateSource);
  const ready = tracked.filter((app) => app.update?.available);
  const rest = tracked.filter((app) => !app.update?.available);
  const lastCheck = tracked.map((app) => app.update?.checkedAt ?? '').sort().pop();
  const update = (id: string, name: string) =>
    shell.run(id, 'Updating', () => backend.installUpdate(id), `Updated ${name}`);

  return (
    <>
      <Header title="Updates" count={ready.length}>
        {lastCheck && <span className="muted">Checked {relativeTime(lastCheck).toLowerCase()}</span>}
        <button
          disabled={!!shell.busy.check || tracked.length === 0}
          onClick={() => void shell.run('check', 'Checking for updates', () => backend.checkUpdates(null))}
        >
          <RefreshCw size={13} /> {shell.busy.check ? 'Checking' : 'Check now'}
        </button>
        {ready.length > 1 && (
          <button
            className="primary"
            disabled={ready.some((app) => shell.busy[app.id])}
            onClick={async () => {
              for (const app of ready) await update(app.id, app.name);
            }}
          >
            Update all
          </button>
        )}
      </Header>
      <div className="scroll page">
        {tracked.length === 0 && (
          <Empty
            title="No update sources"
            text="Apps installed from a release page update here. You can also set a source when you edit an app."
          />
        )}
        {tracked.length > 0 && ready.length === 0 && (
          <Empty title="Everything is up to date" text={`${plural(tracked.length, 'app')} with an update source.`} />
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
                    <span className="mono">{app.version}</span> to <span className="mono">{check.latestVersion}</span>
                    {check.publishedAt && `, released ${formatDate(check.publishedAt)}`}
                    {check.assetSize != null && `, ${formatBytes(check.assetSize)}`}
                  </span>
                </div>
                {check.prerelease && <span className="chip">Prerelease</span>}
                <button
                  className="primary"
                  disabled={!!shell.busy[app.id]}
                  onClick={() => void update(app.id, app.name)}
                >
                  {shell.busy[app.id] ?? 'Update'}
                </button>
              </div>
              {shell.progress[app.id] && <ProgressBar progress={shell.progress[app.id]} />}
              {check.notes && (
                <details>
                  <summary>Release notes</summary>
                  <pre>{check.notes}</pre>
                </details>
              )}
              {check.releaseUrl && (
                <button className="link" onClick={() => void backend.openUrl(check.releaseUrl!).catch(shell.fail)}>
                  Release page <ExternalLink size={11} />
                </button>
              )}
            </article>
          );
        })}
        {rest.length > 0 && <h2 className="group">Other tracked apps</h2>}
        {rest.map((app) => (
          <div key={app.id} className="row static">
            <AppIcon app={app} size={22} />
            <span className="row-name">{app.name}</span>
            <span className="muted mono">{app.version}</span>
            <span className={app.update?.error ? 'row-meta wrap danger' : 'row-meta'}>
              {app.update?.error ?? (app.update ? 'Up to date' : 'Not checked yet')}
            </span>
          </div>
        ))}
      </div>
    </>
  );
}
