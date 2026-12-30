import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowDownToLine,
  ChartNoAxesColumn,
  EyeOff,
  HardDrive,
  LayoutGrid,
  Plus,
  Search,
  Settings as SettingsIcon,
  X,
} from 'lucide-react';
import type { Bootstrap, UpdateProgress } from './types';
import { backend, errorMessage } from './lib/backend';
import { applyAppearance } from './lib/themes';
import { AppIcon, Dialog, type Shell, type View } from './ui';
import { Library } from './views/Library';
import { Add } from './views/Add';
import { Updates } from './views/Updates';
import { Storage } from './views/Storage';
import { Stats } from './views/Stats';
import { Settings } from './views/Settings';

const NAV = [
  { view: 'library', label: 'Library', icon: LayoutGrid },
  { view: 'updates', label: 'Updates', icon: ArrowDownToLine },
  { view: 'storage', label: 'Storage', icon: HardDrive },
  { view: 'stats', label: 'Statistics', icon: ChartNoAxesColumn },
  { view: 'hidden', label: 'Hidden', icon: EyeOff },
  { view: 'settings', label: 'Settings', icon: SettingsIcon },
] as const;

export function App() {
  const [data, setData] = useState<Bootstrap | null>(null);
  const [view, setView] = useState<View>('library');
  const [target, setTarget] = useState<string>();
  const [busy, setBusy] = useState<Shell['busy']>({});
  const [progress, setProgress] = useState<Record<string, UpdateProgress>>({});
  const [toast, setToast] = useState<{ text: string; error: boolean } | null>(null);
  const [palette, setPalette] = useState(false);

  const fail = useCallback((error: unknown) => setToast({ text: errorMessage(error), error: true }), []);

  const run = useCallback<Shell['run']>(
    async (key, label, action, done) => {
      setBusy((all) => ({ ...all, [key]: label }));
      try {
        setData(await action());
        if (done) setToast({ text: done, error: false });
        return true;
      } catch (error) {
        fail(error);
        return false;
      } finally {
        const drop = <T,>({ [key]: _, ...rest }: Record<string, T>) => rest;
        setBusy(drop);
        setProgress(drop);
      }
    },
    [fail],
  );

  const started = useRef(false);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    void run('boot', 'Loading', async () => {
      const boot = await backend.bootstrap();
      const hasSources = boot.apps.some((app) => app.updateSource);
      if (boot.settings.autoCheckUpdates && hasSources) {
        void run('check', 'Checking for updates', () => backend.checkUpdates(null));
      }
      return boot;
    });
  }, [run]);

  useEffect(() => backend.onProgress((item) => setProgress((all) => ({ ...all, [item.appId]: item }))), []);

  useEffect(() => {
    if (data) applyAppearance(data.settings.theme, data.settings.accent);
  }, [data]);

  useEffect(() => {
    if (!toast || toast.error) return;
    const timer = setTimeout(() => setToast(null), 3500);
    return () => clearTimeout(timer);
  }, [toast]);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (!(event.ctrlKey || event.metaKey)) return;
      if (event.key === 'k') setPalette((open) => !open);
      else if (event.key === 'n') go('add');
      else return;
      event.preventDefault();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  const go = (next: View, nextTarget?: string) => {
    setView(next);
    setTarget(nextTarget);
    setPalette(false);
  };

  if (!data) {
    return toast ? (
      <div className="fatal" role="alert">
        <h1>Contained could not open your library</h1>
        <p>{toast.text}</p>
      </div>
    ) : null;
  }

  const shell: Shell = { data, busy, progress, run, fail, go };
  const counts: Partial<Record<View, number>> = {
    library: data.library.appCount - data.library.hiddenCount,
    updates: data.library.updatesAvailable,
    hidden: data.library.hiddenCount,
  };

  return (
    <div className="shell">
      <nav aria-label="Main">
        <button className="nav-search" onClick={() => setPalette(true)}>
          <Search size={14} /> Search <kbd>Ctrl K</kbd>
        </button>
        {NAV.map(({ view: item, label, icon: Icon }) => (
          <button key={item} aria-current={view === item ? 'page' : undefined} onClick={() => go(item)}>
            <Icon size={15} /> {label}
            {!!counts[item] && <span className="count">{counts[item]}</span>}
          </button>
        ))}
        <button className="nav-add" aria-current={view === 'add' ? 'page' : undefined} onClick={() => go('add')}>
          <Plus size={15} /> Add app <kbd>Ctrl N</kbd>
        </button>
        <span className="nav-status muted" role="status">
          {busy.check ?? ''}
        </span>
      </nav>
      <main>
        {(view === 'library' || view === 'hidden') && (
          <Library key={view} shell={shell} hidden={view === 'hidden'} initial={target} />
        )}
        {view === 'add' && <Add key={target} shell={shell} initialPath={target} />}
        {view === 'updates' && <Updates shell={shell} />}
        {view === 'storage' && <Storage shell={shell} />}
        {view === 'stats' && <Stats shell={shell} />}
        {view === 'settings' && <Settings shell={shell} />}
      </main>
      {palette && <Palette shell={shell} onClose={() => setPalette(false)} />}
      {toast && (
        <div className={toast.error ? 'toast error' : 'toast'} role={toast.error ? 'alert' : 'status'}>
          {toast.text}
          <button className="icon-button" aria-label="Dismiss" onClick={() => setToast(null)}>
            <X size={14} />
          </button>
        </div>
      )}
    </div>
  );
}

function Palette({ shell, onClose }: { shell: Shell; onClose: () => void }) {
  const [query, setQuery] = useState('');
  const [index, setIndex] = useState(0);
  const items = useMemo(() => {
    const all = [
      ...shell.data.apps.map((app) => ({
        id: `app-${app.id}`,
        label: `Launch ${app.name}`,
        icon: <AppIcon app={app} size={18} />,
        action: () => void shell.run(app.id, 'Launching', () => backend.launchApp(app.id), `Launched ${app.name}`),
      })),
      { id: 'add', label: 'Add app', icon: <Plus size={15} />, action: () => shell.go('add') },
      ...NAV.map(({ view, label, icon: Icon }) => ({
        id: view,
        label: `Go to ${label}`,
        icon: <Icon size={15} />,
        action: () => shell.go(view),
      })),
    ];
    return all.filter((item) => item.label.toLowerCase().includes(query.trim().toLowerCase()));
  }, [shell, query]);
  const choose = (item?: (typeof items)[number]) => {
    if (!item) return;
    onClose();
    item.action();
  };
  const active = items[Math.min(index, items.length - 1)];
  return (
    <Dialog title="Commands" className="palette" onClose={onClose}>
      <input
        autoFocus
        role="combobox"
        aria-expanded
        aria-controls="palette-list"
        aria-activedescendant={active && `cmd-${active.id}`}
        aria-label="Search apps and commands"
        placeholder="Launch an app or jump to a page"
        value={query}
        onChange={(event) => {
          setQuery(event.target.value);
          setIndex(0);
        }}
        onKeyDown={(event) => {
          if (event.key === 'ArrowDown') setIndex(Math.min(index + 1, items.length - 1));
          else if (event.key === 'ArrowUp') setIndex(Math.max(index - 1, 0));
          else if (event.key === 'Enter') choose(active);
          else return;
          event.preventDefault();
        }}
      />
      <ul id="palette-list" role="listbox" aria-label="Commands">
        {items.map((item) => (
          <li
            key={item.id}
            id={`cmd-${item.id}`}
            role="option"
            aria-selected={item === active}
            ref={(node) => {
              if (item === active) node?.scrollIntoView({ block: 'nearest' });
            }}
            onClick={() => choose(item)}
          >
            {item.icon} {item.label}
          </li>
        ))}
        {items.length === 0 && <li className="muted">Nothing matches “{query}”</li>}
      </ul>
    </Dialog>
  );
}
