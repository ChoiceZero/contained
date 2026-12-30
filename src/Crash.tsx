import { Component, type ReactNode } from 'react';
import { Bug } from 'lucide-react';
import { bugReportUrl } from './lib/about';
import { backend } from './lib/backend';
import { t } from './lib/i18n';

/** Opens a prefilled report in the browser. Nothing is sent until the user submits it there. */
export function ReportBug({ what, onError }: { what?: string; onError?: (error: unknown) => void }) {
  const report = async () => {
    const version = await backend.version().catch(() => '');
    await backend.openUrl(bugReportUrl(version, navigator.platform, what));
  };
  return (
    <button onClick={() => void report().catch(onError ?? console.error)}>
      <Bug size={13} /> {t('report')}
    </button>
  );
}

/** Last resort: a render error shows this screen, not an empty window. */
export class ErrorBoundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <div className="fatal" role="alert">
        <h1>{t('crash.title')}</h1>
        <p className="muted">{t('crash.text')}</p>
        <div className="button-row">
          <button className="primary" onClick={() => location.reload()}>
            {t('crash.reload')}
          </button>
          <ReportBug what={`Screen error: ${error.name}`} />
        </div>
        <details>
          <summary>{t('crash.details')}</summary>
          <pre>{error.stack ?? error.message}</pre>
        </details>
      </div>
    );
  }
}
