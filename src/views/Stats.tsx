import { backend } from '../lib/backend';
import { formatBytes, launchesPerDay, relativeTime } from '../lib/format';
import { AppIcon, Empty, Header, type Shell } from '../ui';

const DAYS = 14;

export function Stats({ shell }: { shell: Shell }) {
  const { apps, events, library } = shell.data;
  const days = launchesPerDay(events, DAYS);
  const peak = Math.max(1, ...days.map((day) => day.count));
  const top = apps
    .filter((app) => app.launchCount > 0)
    .sort((a, b) => b.launchCount - a.launchCount)
    .slice(0, 6);
  const label = (date: Date) => date.toLocaleDateString('en-US', { month: 'short', day: 'numeric' });

  return (
    <>
      <Header title="Statistics" />
      <div className="scroll page">
        <dl className="figures">
          <div>
            <dt>Apps</dt>
            <dd>{library.appCount}</dd>
          </div>
          <div>
            <dt>Launches</dt>
            <dd>{apps.reduce((sum, app) => sum + app.launchCount, 0)}</dd>
          </div>
          <div>
            <dt>Library size</dt>
            <dd>{formatBytes(library.totalBytes)}</dd>
          </div>
          <div>
            <dt>App data</dt>
            <dd>{formatBytes(library.dataBytes)}</dd>
          </div>
        </dl>

        <h2 className="group">Launches, last {DAYS} days</h2>
        <div className="chart" role="img" aria-label={days.map((d) => `${label(d.date)}: ${d.count}`).join(', ')}>
          {days.map((day) => (
            <div key={day.day} title={`${label(day.date)}: ${day.count}`}>
              <span className="chart-value">{day.count === peak && day.count > 0 ? day.count : ''}</span>
              <i style={{ height: `${(day.count / peak) * 100}%` }} />
            </div>
          ))}
        </div>
        <div className="chart-axis muted">
          <span>{label(days[0].date)}</span>
          <span>Today</span>
        </div>

        <div className="columns">
          <section>
            <h2 className="group">Most launched</h2>
            {top.length === 0 && <p className="muted">Launch an app and it shows up here.</p>}
            {top.map((app) => (
              <div key={app.id} className="row static">
                <AppIcon app={app} size={20} />
                <span className="row-name">{app.name}</span>
                <span className="row-meta num">{app.launchCount}</span>
              </div>
            ))}
          </section>
          <section>
            <h2 className="group">
              Activity
              {events.length > 0 && (
                <button
                  className="link"
                  onClick={() => void shell.run('events', 'Clearing', backend.clearEvents, 'Activity cleared')}
                >
                  Clear
                </button>
              )}
            </h2>
            {events.length === 0 && <Empty title="No activity" text="Installs, launches and updates appear here." />}
            {events.slice(0, 12).map((event) => (
              <div key={event.id} className="row static">
                <span className="row-name">{event.message}</span>
                <span className="row-meta">{relativeTime(event.timestamp)}</span>
              </div>
            ))}
          </section>
        </div>
      </div>
    </>
  );
}
