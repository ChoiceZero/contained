import { useEffect, useState } from 'react';
import { Code, Copy, ExternalLink, Heart, User } from 'lucide-react';
import icon from '../../assets/icon.svg';
import privacy from '../../PRIVACY.md?raw';
import { ReportBug } from '../Crash';
import { ABOUT } from '../lib/about';
import { backend, errorMessage } from '../lib/backend';
import { formatDate } from '../lib/format';
import { locale, t } from '../lib/i18n';
import type { ReleaseNotes, UpdateCheck } from '../types';
import { Empty, Header, Markdown, Tabs, type Shell } from '../ui';

type Tab = 'about' | 'changelog' | 'licenses' | 'privacy';

export function About({
  shell,
  newer,
  onCheck,
}: {
  shell: Shell;
  newer: UpdateCheck | null;
  onCheck: (check: UpdateCheck) => void;
}) {
  const [tab, setTab] = useState<Tab>('about');
  return (
    <>
      <Header title={t('nav.about')}>
        <Tabs
          tabs={[
            { id: 'about', label: 'Contained' },
            { id: 'changelog', label: t('about.changelog') },
            { id: 'licenses', label: t('about.licenses') },
            { id: 'privacy', label: t('about.privacy') },
          ]}
          value={tab}
          onChange={setTab}
        />
      </Header>
      <div key={tab} className="scroll page narrow prose">
        {tab === 'about' && <Overview shell={shell} newer={newer} onCheck={onCheck} />}
        {tab === 'changelog' && <Changelog shell={shell} />}
        {tab === 'licenses' && <Licenses shell={shell} />}
        {tab === 'privacy' && (
          <>
            {locale() !== 'en' && <p className="hint">{t('about.privacyEnglish')}</p>}
            <div lang="en">
              <Markdown text={privacy} />
            </div>
          </>
        )}
      </div>
    </>
  );
}

function Overview({ shell, newer, onCheck }: Parameters<typeof About>[0]) {
  const [version, setVersion] = useState('');
  const [state, setState] = useState<'idle' | 'checking' | 'current'>('idle');
  useEffect(() => {
    backend.version().then(setVersion, shell.fail);
  }, [shell.fail]);
  const { os, arch } = shell.data.system;
  const open = (url: string) => () => void backend.openUrl(url).catch(shell.fail);
  const check = async () => {
    setState('checking');
    try {
      const result = await backend.checkSelf(true);
      onCheck(result);
      setState(result.available ? 'idle' : 'current');
    } catch (error) {
      setState('idle');
      shell.fail(error);
    }
  };
  return (
    <>
      <div className="details-head">
        <img src={icon} width="56" height="56" alt="" />
        <div>
          <h2>Contained</h2>
          <p className="muted">{t('about.text')}</p>
        </div>
      </div>
      <div className="setting">
        <div>
          <h3>
            {t('field.version')}{' '}
            <span className="mono">{version === '0.0.0' ? t('about.development') : version}</span>
          </h3>
          <p className="muted" role="status">
            {newer?.available
              ? t('self.available', { version: newer.latestVersion! })
              : state === 'current'
                ? t('self.current')
                : `${os} ${arch}`}
          </p>
        </div>
        <div className="button-row">
          <button
            className="icon-button"
            aria-label={t('about.copy')}
            title={t('about.copy')}
            onClick={() =>
              void navigator.clipboard.writeText(`Contained ${version} (${os} ${arch})`).catch(shell.fail)
            }
          >
            <Copy size={13} />
          </button>
          {newer?.available && newer.releaseUrl ? (
            <button className="primary" onClick={open(newer.releaseUrl)}>
              {t('self.get')} <ExternalLink size={12} />
            </button>
          ) : (
            <button disabled={state === 'checking'} onClick={() => void check()}>
              {t(state === 'checking' ? 'busy.checking' : 'updates.check')}
            </button>
          )}
        </div>
      </div>
      <div className="setting">
        <div>
          <h3>{t('about.developer')}</h3>
          <p className="muted">{ABOUT.developer.name}</p>
        </div>
        <button onClick={open(ABOUT.developer.url)}>
          <User size={13} /> GitHub
        </button>
      </div>
      <div className="setting">
        <div>
          <h3>{t('about.source')}</h3>
          <p className="muted">{t('about.license')}</p>
        </div>
        <button onClick={open(ABOUT.repository)}>
          <Code size={13} /> {t('source.repo')}
        </button>
      </div>
      <div className="setting">
        <div>
          <h3>{t('about.support')}</h3>
          <p className="muted">{t('about.supportText')}</p>
        </div>
        <button onClick={open(ABOUT.sponsor)}>
          <Heart size={13} /> GitHub Sponsors
        </button>
      </div>
      <div className="setting">
        <div>
          <h3>{t('help.problem')}</h3>
          <p className="muted">{t('help.problemText')}</p>
        </div>
        <ReportBug onError={shell.fail} />
      </div>
    </>
  );
}

function Changelog({ shell }: { shell: Shell }) {
  const [releases, setReleases] = useState<ReleaseNotes[] | string | null>(null);
  useEffect(() => {
    backend.changelog().then(setReleases, (error: unknown) => setReleases(errorMessage(error)));
  }, []);
  const all = (
    <button onClick={() => void backend.openUrl(`${ABOUT.repository}/releases`).catch(shell.fail)}>
      {t('about.allReleases')} <ExternalLink size={12} />
    </button>
  );
  if (releases === null) return <p className="loading">{t('loading')}</p>;
  if (typeof releases === 'string') {
    return (
      <Empty title={t('about.changelogError')} text={releases}>
        {all}
      </Empty>
    );
  }
  if (releases.length === 0) {
    return <Empty title={t('about.noReleases')} text={t('about.noReleasesText')} />;
  }
  return (
    <>
      {releases.map((release) => (
        <section key={release.version}>
          <h2>
            {release.version}{' '}
            {release.publishedAt && <span className="muted">{formatDate(release.publishedAt)}</span>}
          </h2>
          {release.notes && <Markdown text={release.notes} />}
        </section>
      ))}
      {all}
    </>
  );
}

interface LicenseData {
  packages: { name: string; version: string; license: string; texts: number[] }[];
  texts: string[];
}

function Licenses({ shell }: { shell: Shell }) {
  const [data, setData] = useState<LicenseData | null>(null);
  const [open, setOpen] = useState<string>();
  useEffect(() => {
    import('../generated/licenses.json').then((module) => setData(module.default), shell.fail);
  }, [shell.fail]);
  if (!data) return <p className="loading">{t('loading')}</p>;
  return (
    <>
      <p>{t('about.licensesText', { count: data.packages.length })}</p>
      <div className="licenses">
        {data.packages.map((item) => {
          const id = `${item.name} ${item.version}`;
          return (
            <details key={id} open={open === id} onToggle={(event) => event.currentTarget.open && setOpen(id)}>
              <summary>
                <span className="row-name">{item.name}</span> <span className="mono">{item.version}</span>
                <span className="row-meta">{item.license}</span>
              </summary>
              {open === id && <pre>{item.texts.map((index) => data.texts[index]).join('\n\n')}</pre>}
            </details>
          );
        })}
      </div>
    </>
  );
}
