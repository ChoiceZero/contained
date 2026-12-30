import { ACCENT_SWATCHES, THEMES } from '../lib/themes';
import { backend } from '../lib/backend';
import type { SettingsPatch } from '../types';
import { Header, type Shell } from '../ui';

export function Settings({ shell }: { shell: Shell }) {
  const { settings, library, system } = shell.data;
  const save = (patch: SettingsPatch, done?: string) =>
    void shell.run('settings', 'Saving', () => backend.updateSettings(patch), done);
  const chooseLibrary = async () => {
    const path = await backend.pick('folder', 'Choose library folder').catch(shell.fail);
    if (path) save({ libraryDir: path }, 'Library folder changed');
  };

  return (
    <>
      <Header title="Settings" />
      <div className="scroll page narrow">
        <h2 className="group">Theme</h2>
        <div className="themes" role="radiogroup" aria-label="Theme">
          {THEMES.map((theme) => (
            <button
              key={theme.id}
              role="radio"
              aria-checked={settings.theme === theme.id}
              className="theme"
              title={theme.description}
              onClick={() => save({ theme: theme.id })}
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
            <h3>Accent</h3>
            <p className="muted">Used for primary buttons and selection.</p>
          </div>
          <div className="swatches">
            {ACCENT_SWATCHES.map((swatch) => (
              <button
                key={swatch.value}
                className="swatch"
                aria-label={swatch.name}
                title={swatch.name}
                aria-pressed={settings.accent === swatch.value}
                style={{ background: swatch.value }}
                onClick={() => save({ accent: swatch.value })}
              />
            ))}
            <input
              type="color"
              aria-label="Custom accent"
              title="Custom accent"
              key={settings.accent}
              defaultValue={settings.accent ?? '#6e6ade'}
              onBlur={(event) => event.target.value !== (settings.accent ?? '#6e6ade') && save({ accent: event.target.value })}
            />
            <button className="quiet" disabled={!settings.accent} onClick={() => save({ accent: '' })}>
              Reset
            </button>
          </div>
        </div>

        <h2 className="group">Library</h2>
        <div className="setting">
          <div>
            <h3>Folder</h3>
            <p className="mono muted">{library.path}</p>
            <p className="muted">Changing it does not move apps you already have.</p>
          </div>
          <div className="button-row">
            <button className="quiet" onClick={() => void backend.openFolder(library.path).catch(shell.fail)}>
              Open
            </button>
            <button onClick={() => void chooseLibrary()}>Change</button>
          </div>
        </div>
        <label className="setting">
          <div>
            <h3>Check for updates on start</h3>
            <p className="muted">Asks each app’s release page once when Contained opens.</p>
          </div>
          <input
            type="checkbox"
            checked={settings.autoCheckUpdates}
            onChange={(event) => save({ autoCheckUpdates: event.target.checked })}
          />
        </label>
        <p className="muted">
          Contained 0.1.0 on {system.os} {system.arch}
        </p>
      </div>
    </>
  );
}
