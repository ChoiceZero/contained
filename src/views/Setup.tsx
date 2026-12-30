import icon from '../../assets/icon.svg';
import { backend } from '../lib/backend';
import { t } from '../lib/i18n';
import type { Shell } from '../ui';
import { AppearanceSettings, BehaviorSettings, LibraryFolder } from './Settings';

/** First start. Every choice is saved at once and has a working default. */
export function Setup({ shell }: { shell: Shell }) {
  return (
    <div className="setup scroll">
      <img src={icon} width="44" height="44" alt="" />
      <h1>{t('setup.title')}</h1>
      <p className="muted">{t('setup.text')}</p>
      <AppearanceSettings shell={shell} />
      <LibraryFolder shell={shell} />
      <BehaviorSettings shell={shell} />
      <div className="dialog-actions">
        <button
          className="primary"
          disabled={!!shell.busy.settings}
          onClick={() => void shell.run('settings', '', () => backend.updateSettings({ setupDone: true }))}
        >
          {t('setup.done')}
        </button>
      </div>
    </div>
  );
}
