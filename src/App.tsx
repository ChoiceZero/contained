import { useCallback, useEffect, useRef, useState } from 'react';
import {
  ArrowDownToLine,
  ChartNoAxesColumn,
  CircleHelp,
  EyeOff,
  HardDrive,
  Info,
  LayoutGrid,
  Plus,
  Search,
  Settings as SettingsIcon,
  X,
} from 'lucide-react';
import type { Bootstrap, UpdateCheck, UpdateProgress } from './types';
import { backend, errorMessage } from './lib/backend';
import { setLanguage, t } from './lib/i18n';
import { applyAppearance } from './lib/themes';
import { AppIcon, Dialog, type Shell, type View } from './ui';
import { About } from './views/About';
import { Help } from './views/Help';
import { Library, launch } from './views/Library';
import { Add } from './views/Add';
import { Updates } from './views/Updates';
import { Storage } from './views/Storage';
import { Stats } from './views/Stats';
import { Settings } from './views/Settings';
import { Setup } from './views/Setup';
import { ReportBug } from './Crash';

const NAV = [
  { view: 'library', label: 'nav.library', icon: LayoutGrid },
  { view: 'updates', label: 'nav.updates', icon: ArrowDownToLine },
  { view: 'storage', label: 'nav.storage', icon: HardDrive },
  { view: 'stats', label: 'nav.stats', icon: ChartNoAxesColumn },
  { view: 'hidden', label: 'nav.hidden', icon: EyeOff },
  { view: 'settings', label: 'nav.settings', icon: SettingsIcon },
  { view: 'help', label: 'nav.help', icon: CircleHelp },
  { view: 'about', label: 'nav.about', icon: Info },
] as const;

export function App() {
  const [data, setData] = useState<Bootstrap | null>(null);
  const [view, setView] = useState<View>('library');
  const [target, setTarget] = useState<string>();
  const [busy, setBusy] = useState<Shell['busy']>({});
  const [progress, setProgress] = useState<Record<string, UpdateProgress>>({});
  const [toast, setToast] = useState<{ text: string; error: boolean } | null>(null);
  const [palette, setPalette] = useState(false);
  const [newer, setNewer] = useState<UpdateCheck | null>(null);

  const fail = useCallback((error: unknown) => setToast({ text: errorMessage(error), error: true }), []);

  const run = useCallback<Shell['run']>(
    async (key, label, action, done) => {
      setBusy((all) => ({ ...all, [key]: label }));
      try {
        const next = await action();
        setLanguage(next.settings.language);
        setData(next);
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

  const boot = useCallback(
    () =>
      run('boot', '', async () => {
        const first = await backend.bootstrap();
        if (first.settings.setupDone && first.settings.autoCheckUpdates) {
          if (first.apps.some((app) => app.updateSource)) {
            void run('check', t('busy.checking'), () => backend.checkUpdates(null));
          }
          // Nobody asked for this one, so it fails without a message.
          backend.checkSelf(false).then(setNewer, () => {});
        }
        return first;
      }),
    [run],
  );
  const started = useRef(false);
  useEffect(() => {
    if (!started.current) void boot();
    started.current = true;
  }, [boot]);

  useEffect(() => {
    const onError = (event: ErrorEvent | PromiseRejectionEvent) =>
      fail('reason' in event ? event.reason : event.message);
    window.addEventListener('error', onError);
    window.addEventListener('unhandledrejection', onError);
    return () => {
      window.removeEventListener('error', onError);
      window.removeEventListener('unhandledrejection', onError);
    };
  }, [fail]);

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
      if (!(event.ctrlKey || event.metaKey) || !data?.settings.setupDone) return;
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
        <h1>{t('fatal.title')}</h1>
        <p>{toast.text}</p>
        <p className="muted">{t('fatal.text')}</p>
        <div className="button-row">
          <button className="primary" onClick={() => void boot().then((ok) => ok && setToast(null))}>
            {t('retry')}
          </button>
          <ReportBug what="Startup error" />
        </div>
      </div>
    ) : (
      <p className="loading" role="status">
        {t('loading')}
      </p>
    );
  }

  const shell: Shell = { data, busy, progress, run, fail, go };
  const nav = NAV.filter((item) => item.view !== 'stats' || data.settings.statistics);
  const notice = toast && (
    <div className={toast.error ? 'toast error' : 'toast'} role={toast.error ? 'alert' : 'status'}>
      {toast.text}
      <button className="icon-button" aria-label={t('dismiss')} onClick={() => setToast(null)}>
        <X size={14} />
      </button>
    </div>
  );
  if (!data.settings.setupDone) {
    return (
      <>
        <Setup shell={shell} />
        {notice}
      </>
    );
  }
  const counts: Partial<Record<View, number>> = {
    library: data.library.appCount - data.library.hiddenCount,
    updates: data.library.updatesAvailable,
    hidden: data.library.hiddenCount,
  };

  return (
    <div className="shell">
      <nav aria-label={t('nav.main')}>
        <button className="nav-search" onClick={() => setPalette(true)}>
          <Search size={14} /> {t('nav.search')} <kbd>Ctrl K</kbd>
        </button>
        {nav.map(({ view: item, label, icon: Icon }) => (
          <button key={item} aria-current={view === item ? 'page' : undefined} onClick={() => go(item)}>
            <Icon size={15} /> {t(label)}
            {!!counts[item] && <span className="count">{counts[item]}</span>}
          </button>
        ))}
        <button className="nav-add" aria-current={view === 'add' ? 'page' : undefined} onClick={() => go('add')}>
          <Plus size={15} /> {t('nav.add')} <kbd>Ctrl N</kbd>
        </button>
        <span className="nav-status muted" role="status">
          {busy.check ?? ''}
        </span>
        {newer?.available && (
          <button className="nav-update" onClick={() => go('about')}>
            <ArrowDownToLine size={15} /> {t('self.available', { version: newer.latestVersion! })}
          </button>
        )}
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
        {view === 'help' && <Help key={target} shell={shell} initial={target} />}
        {view === 'about' && <About shell={shell} newer={newer} onCheck={setNewer} />}
      </main>
      {palette && <Palette shell={shell} nav={nav} onClose={() => setPalette(false)} />}
      {notice}
    </div>
  );
}

function Palette({ shell, nav, onClose }: { shell: Shell; nav: (typeof NAV)[number][]; onClose: () => void }) {
  const [query, setQuery] = useState('');
  const [index, setIndex] = useState(0);
  const items = [

    ...shell.data.apps.map((app) => ({
      id: `app-${app.id}`,
      label: t('app.launchName', { name: app.name }),
      icon: <AppIcon app={app} size={18} />,
      action: () => launch(shell, app),
    })),
    { id: 'add', label: t('nav.add'), icon: <Plus size={15} />, action: () => shell.go('add') },
    ...nav.map(({ view, label, icon: Icon }) => ({
      id: view,
      label: t('palette.go', { page: t(label) }),
      icon: <Icon size={15} />,
      action: () => shell.go(view),
    })),
  ].filter((item) => item.label.toLowerCase().includes(query.trim().toLowerCase()));
  const choose = (item?: (typeof items)[number]) => {
    if (!item) return;
    onClose();
    item.action();
  };
  const active = items[Math.min(index, items.length - 1)];
  return (
    <Dialog title={t('palette.title')} className="palette" onClose={onClose}>
      <input
        autoFocus
        role="combobox"
        aria-expanded
        aria-controls="palette-list"
        aria-activedescendant={active && `cmd-${active.id}`}
        aria-label={t('palette.title')}
        placeholder={t('palette.placeholder')}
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
      <ul id="palette-list" role="listbox" aria-label={t('palette.title')}>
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
        {items.length === 0 && <li className="muted">{t('palette.none', { query })}</li>}
      </ul>
    </Dialog>
  );
}
