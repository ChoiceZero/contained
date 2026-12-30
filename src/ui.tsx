import { useEffect, useRef, type ReactNode } from 'react';
import { X } from 'lucide-react';
import type { AppView, Bootstrap, UpdateProgress, UpdateSource } from './types';
import { formatBytes, glyphFor } from './lib/format';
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

export type View = 'library' | 'hidden' | 'updates' | 'storage' | 'stats' | 'settings' | 'add';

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
          <button className="icon-button" aria-label="Close" onClick={onClose}>
            <X size={15} />
          </button>
        </div>
        {children}
      </div>
    </dialog>
  );
}

export function ProgressBar({ progress }: { progress: UpdateProgress }) {
  const { stage, downloaded, total, message } = progress;
  const ratio = stage === 'downloading' && downloaded != null && total ? downloaded / total : null;
  return (
    <div className="progress">
      <progress aria-label={message} {...(ratio == null ? {} : { value: ratio })} />
      <span className="muted">
        {message}
        {ratio != null && ` · ${formatBytes(downloaded!)} of ${formatBytes(total!)}`}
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
      <Field label="Updates from">
        <select
          value={draft.kind}
          onChange={(e) => onChange({ ...draft, kind: e.target.value as SourceDraft['kind'] })}
        >
          <option value="">No update source</option>
          <option value="github">GitHub releases</option>
          <option value="manifest">JSON manifest</option>
        </select>
      </Field>
      {draft.kind && (
        <Field label={draft.kind === 'github' ? 'Repository' : 'Manifest URL'}>
          <input
            value={draft.location}
            onChange={(e) => onChange({ ...draft, location: e.target.value })}
            placeholder={draft.kind === 'github' ? 'owner/repo' : 'https://example.com/app.json'}
          />
        </Field>
      )}
      {draft.kind === 'github' && (
        <>
          <Field label="File filter" hint="* matches anything. Leave empty to pick the best file for this system.">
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
            Include prereleases
          </label>
        </>
      )}
    </>
  );
}
