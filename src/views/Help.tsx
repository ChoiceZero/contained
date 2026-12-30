import { useState } from 'react';
import { ReportBug } from '../Crash';
import { t, type Key } from '../lib/i18n';
import { Header, Tabs, type Shell } from '../ui';

const TOPICS = ['install', 'update', 'keep', 'outside', 'wrongFile', 'limit', 'running', 'move'] as const;
const SHORTCUTS = [
  ['Ctrl K', 'help.keyPalette'],
  ['Ctrl N', 'help.keyAdd'],
  ['↑ ↓', 'help.keyMove'],
  ['Esc', 'help.keyClose'],
] as const;
const TUTORIALS: { id: 'first' | 'source' | 'folder'; steps: number; view: 'add' | 'library' }[] = [
  { id: 'first', steps: 5, view: 'add' },
  { id: 'folder', steps: 4, view: 'add' },
  { id: 'source', steps: 4, view: 'library' },
];

export function Help({ shell, initial }: { shell: Shell; initial?: string }) {
  const [tab, setTab] = useState<'help' | 'tutorials'>(initial === 'tutorials' ? 'tutorials' : 'help');
  return (
    <>
      <Header title={t('nav.help')}>
        <Tabs
          tabs={[
            { id: 'help', label: t('help.questions') },
            { id: 'tutorials', label: t('help.tutorials') },
          ]}
          value={tab}
          onChange={setTab}
        />
      </Header>
      <div key={tab} className="scroll page narrow prose">
        {tab === 'help' ? (
          <>
            {TOPICS.map((topic) => (
              <section key={topic}>
                <h2>{t(`help.${topic}.q`)}</h2>
                <p>{t(`help.${topic}.a`)}</p>
              </section>
            ))}
            <h2>{t('help.shortcuts')}</h2>
            <dl className="keys">
              {SHORTCUTS.map(([keys, label]) => (
                <div key={keys}>
                  <dt>
                    <kbd>{keys}</kbd>
                  </dt>
                  <dd>{t(label)}</dd>
                </div>
              ))}
            </dl>
            <h2>{t('help.problem')}</h2>
            <p>{t('help.problemText')}</p>
            <ReportBug onError={shell.fail} />
          </>
        ) : (
          TUTORIALS.map(({ id, steps, view }) => (
            <section key={id}>
              <h2>{t(`tutorial.${id}.title`)}</h2>
              <ol>
                {Array.from({ length: steps }, (_, index) => (
                  <li key={index}>{t(`tutorial.${id}.${index + 1}` as Key)}</li>
                ))}
              </ol>
              <button onClick={() => shell.go(view)}>{t(view === 'add' ? 'nav.add' : 'nav.library')}</button>
            </section>
          ))
        )}
      </div>
    </>
  );
}
