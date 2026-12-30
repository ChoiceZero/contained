import { formatBytes, formatDate, launchesPerDay, relativeTime } from '../lib/format';
import { t, translateMessage } from '../lib/i18n';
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
  const label = (date: Date) => formatDate(date.toISOString(), false);

  return (
    <>
      <Header title={t('nav.stats')} />
      <div className="scroll page">
        <dl className="figures">
          <div>
            <dt>{t('stats.apps')}</dt>
            <dd>{library.appCount}</dd>
          </div>
          <div>
            <dt>{t('field.launches')}</dt>
            <dd>{apps.reduce((sum, app) => sum + app.launchCount, 0)}</dd>
          </div>
          <div>
            <dt>{t('stats.size')}</dt>
            <dd>{formatBytes(library.totalBytes)}</dd>
          </div>
          <div>
            <dt>{t('stats.data')}</dt>
            <dd>{formatBytes(library.dataBytes)}</dd>
          </div>
        </dl>

        <h2 className="group">{t('stats.chart', { count: DAYS })}</h2>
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
          <span>{t('stats.today')}</span>
        </div>

        <div className="columns">
          <section>
            <h2 className="group">{t('stats.top')}</h2>
            {top.length === 0 && <p className="muted">{t('stats.topEmpty')}</p>}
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
              {t('stats.activity')}
            </h2>
            {events.length === 0 && <Empty title={t('stats.noneTitle')} text={t('stats.noneText')} />}
            {events.slice(0, 12).map((event) => (
              <div key={event.id} className="row static">
                <span className="row-name">{translateMessage(event.message)}</span>
                <span className="row-meta">{relativeTime(event.timestamp)}</span>
              </div>
            ))}
          </section>
        </div>
      </div>
    </>
  );
}
