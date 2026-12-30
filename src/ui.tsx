import { useEffect, useRef, type ReactNode } from 'react';
import { X } from 'lucide-react';
import type { AppView, Bootstrap, UpdateProgress, UpdateSource } from './types';
import { formatBytes, glyphFor } from './lib/format';
import { t, translateMessage } from './lib/i18n';
import { readableOn } from './lib/themes';

/** Everything a view needs from the app shell. */
export interface Shell {
  data: Bootstrap;
  /** Label of each running action, keyed by app id or a fixed name. */
  busy: Record<string, string>;
  progress: Record<string, UpdateProgress>;
  /** Runs an action, refreshes the library and reports failures. Resolves to success. */
  run: (key: string, label: string, action: () => Promise<Bootstrap>, done?: string) => Promise<boolean>;
  fail: (error: unknown) => void;
  go: (view: View, target?: string) => void;
}

export type View = 'library' | 'hidden' | 'updates' | 'storage' | 'stats' | 'settings' | 'add' | 'help' | 'about';

/** The Rust side stores the default category in English. */
export const categoryName = (category: string) => (category === 'Other' ? t('category.other') : category);

export function AppIcon({ app, size = 24 }: { app: Pick<AppView, 'icon' | 'name' | 'color'>; size?: number }) {
  return (
    <span
      className="app-icon"
      aria-hidden
      style={{
        width: size,
        height: size,
        fontSize: size * 0.5,
        background: app.color,
        color: readableOn(app.color),
      }}
    >
      {glyphFor(app.icon === 'box' ? '' : app.icon, app.name)}
    </span>
  );
}

export function Header({ title, count, children }: { title: string; count?: number; children?: ReactNode }) {
  return (
    <header className="view-header">
      <h1>{title}</h1>
      {count != null && <span className="count">{count}</span>}
      <div className="view-actions">{children}</div>
    </header>
  );
}

export function Empty({ title, text, children }: { title: string; text: string; children?: ReactNode }) {
  return (
    <div className="empty">
      <h2>{title}</h2>
      <p>{text}</p>
      {children}
    </div>
  );
}

export function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <label className="field">
      <span className="field-label">{label}</span>
      {children}
      {hint && <span className="hint">{hint}</span>}
    </label>
  );
}

export function Dialog({
  title,
  onClose,
  children,
  className = '',
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  className?: string;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    ref.current?.showModal();
  }, []);
  return (
    <dialog
      ref={ref}
      className={className}
      aria-label={title}
      onClose={onClose}
      onMouseDown={(event) => event.target === ref.current && onClose()}
    >
      <div className="dialog-body">
        <div className="dialog-title">
          <h2>{title}</h2>
          <button className="icon-button" aria-label={t('close')} onClick={onClose}>
            <X size={15} />
          </button>
        </div>
        {children}
      </div>
    </dialog>
  );
}

export function ProgressBar({ progress }: { progress: UpdateProgress }) {
  const { stage, downloaded, total } = progress;
  const message = translateMessage(progress.message);
  const ratio = stage === 'downloading' && downloaded != null && total ? downloaded / total : null;
  return (
    <div className="progress">
      <progress aria-label={message} {...(ratio == null ? {} : { value: ratio })} />
      <span className="muted">
        {message}
        {ratio != null && ` · ${t('progress.of', { done: formatBytes(downloaded!), total: formatBytes(total!) })}`}
      </span>
    </div>
  );
}

/** Form state for an update source; `kind: ''` means none. */
export interface SourceDraft {
  kind: '' | 'github' | 'manifest';
  location: string;
  asset: string;
  prerelease: boolean;
}

export function draftFrom(source: UpdateSource | null): SourceDraft {
  return {
    kind: source?.kind ?? '',
    location: source?.kind === 'github' ? source.repo : (source?.url ?? ''),
    asset: (source?.kind === 'github' && source.asset) || '',
    prerelease: source?.kind === 'github' && !!source.prerelease,
  };
}

export function toSource(draft: SourceDraft): UpdateSource | null {
  if (!draft.kind || !draft.location.trim()) return null;
  return draft.kind === 'github'
    ? { kind: 'github', repo: draft.location, asset: draft.asset || null, prerelease: draft.prerelease }
    : { kind: 'manifest', url: draft.location };
}

export function SourceFields({ draft, onChange }: { draft: SourceDraft; onChange: (draft: SourceDraft) => void }) {
  return (
    <>
      <Field label={t('source.label')}>
        <select
          value={draft.kind}
          onChange={(e) => onChange({ ...draft, kind: e.target.value as SourceDraft['kind'] })}
        >
          <option value="">{t('source.none')}</option>
          <option value="github">{t('source.github')}</option>
          <option value="manifest">{t('source.manifest')}</option>
        </select>
      </Field>
      {draft.kind && (
        <Field label={t(draft.kind === 'github' ? 'source.repo' : 'source.url')}>
          <input
            value={draft.location}
            onChange={(e) => onChange({ ...draft, location: e.target.value })}
            placeholder={draft.kind === 'github' ? 'owner/repo' : 'https://example.com/app.json'}
          />
        </Field>
      )}
      {draft.kind === 'github' && (
        <>
          <Field label={t('source.filter')} hint={t('source.filterHint')}>
            <input
              className="mono"
              value={draft.asset}
              onChange={(e) => onChange({ ...draft, asset: e.target.value })}
              placeholder="App-*-x86_64.AppImage"
            />
          </Field>
          <label className="check">
            <input
              type="checkbox"
              checked={draft.prerelease}
              onChange={(e) => onChange({ ...draft, prerelease: e.target.checked })}
            />
            {t('prereleases')}
          </label>
        </>
      )}
    </>
  );
}

export function Tabs<T extends string>({
  tabs,
  value,
  onChange,
}: {
  tabs: { id: T; label: string }[];
  value: T;
  onChange: (id: T) => void;
}) {
  return (
    <div className="tabs" role="tablist">
      {tabs.map((tab) => (
        <button key={tab.id} role="tab" aria-selected={tab.id === value} onClick={() => onChange(tab.id)}>
          {tab.label}
        </button>
      ))}
    </div>
  );
}

export function Toggle({
  label,
  hint,
  checked,
  onChange,
}: {
  label: string;
  hint: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <label className="setting">
      <div>
        <h3>{label}</h3>
        <p className="muted">{hint}</p>
      </div>
      <input type="checkbox" checked={checked} onChange={(event) => onChange(event.target.checked)} />
    </label>
  );
}

/** Headings, lists and paragraphs. Everything is plain text, so untrusted notes stay harmless. */
export function Markdown({ text }: { text: string }) {
  const plain = (line: string) =>
    line.replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1').replace(/<[^>]+>/g, '').replace(/\*\*|__|`/g, '');
  const blocks: ReactNode[] = [];
  let list: string[] = [];
  let paragraph: string[] = [];
  const flush = () => {
    const key = blocks.length;
    if (list.length) blocks.push(<ul key={key}>{list.map((item, index) => <li key={index}>{item}</li>)}</ul>);
    if (paragraph.length) blocks.push(<p key={`p${key}`}>{paragraph.join(' ')}</p>);
    list = [];
    paragraph = [];
  };
  for (const line of text.split('\n').map((raw) => raw.trim())) {
    const heading = /^#{1,6}\s+(.*)/.exec(line);
    const item = /^[-*+]\s+(.*)/.exec(line);
    if (item) {
      if (paragraph.length) flush();
      list.push(plain(item[1]));
    } else if (heading) {
      flush();
      blocks.push(<h3 key={blocks.length}>{plain(heading[1])}</h3>);
    } else if (!line) flush();
    else if (list.length) list[list.length - 1] += ` ${plain(line)}`;
    else paragraph.push(plain(line));
  }
  flush();
  return <div className="markdown">{blocks}</div>;
}
