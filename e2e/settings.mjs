// Everything around the library: setup, grid, statistics, backups, languages, help, about, error screens.
import assert from 'node:assert/strict';
import { existsSync, readFileSync, renameSync, rmSync } from 'node:fs';
import { join } from 'node:path';
import {
  button, click, dataDir, find, gone, home, library, manifest, nav, releases, row, run, see, shot, test, until,
} from './harness.mjs';

const settings = () => JSON.parse(readFileSync(join(dataDir, 'settings.json'), 'utf8'));
const saved = (what, check) => until(what, () => check(settings()));
const toggle = (label) => click(`//label[.//h3='${label}']/input`);
const dataButton = (title) => `//div[contains(@class,'setting')][.//h3='${title}']/button`;
const language = (id) =>
  run(
    `const select = document.querySelector('select.fit');
     Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set.call(select, arguments[0]);
     select.dispatchEvent(new Event('change', { bubbles: true }));`,
    id,
  );
/** Answers one Tauri command from the test. Native dialogs cannot be driven. */
const answer = (command, value) =>
  run(
    `const [command, value] = arguments, real = window.fetch;
     window.fetch = (url, ...rest) => decodeURIComponent(String(url)).endsWith('/' + command)
       ? Promise.resolve(new Response(JSON.stringify(value), { headers: { 'Content-Type': 'application/json', 'Tauri-Response': 'ok' } }))
       : real(url, ...rest);`,
    command,
    value,
  );

await test(async () => {
  // First start: setup, in another language and back.
  await see('Welcome to Contained');
  await language('es');
  await see('Te damos la bienvenida a Contained');
  await language('en');
  await see('Welcome to Contained');
  await shot('setup');
  await click(button('Start using Contained'));
  await saved('setup', (now) => now.setupDone);

  // Grid view, with arrow keys.
  await click(button('Grid'));
  await saved('grid', (now) => now.grid);
  await until('tiles', () => find("//div[@class='tiles']"));
  await click("//button[@data-app='obsidian']");
  await see('Stored data');
  await shot('grid');
  await click("//button[@data-app='obsidian']");
  await run(`document.activeElement.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }))`);
  assert.equal(await run('return document.activeElement.dataset.app'), 'libreoffice');

  // Statistics off: nothing shown, nothing recorded.
  await click(nav('Settings'));
  await toggle('Statistics');
  await saved('statistics off', (now) => !now.statistics);
  await shot('settings');
  await gone('Statistics\nHidden');
  const events = () => JSON.parse(readFileSync(join(dataDir, 'events.json'), 'utf8'));
  const before = events();
  const launches = manifest('vlc').launchCount;
  await click(nav('Library'));
  await click(button('Launch VLC'));
  await until('launch', () => existsSync(join(library, 'vlc/launched.txt')));
  await see('Launched VLC');
  assert.equal(manifest('vlc').launchCount, launches);
  assert.deepEqual(events(), before);

  // Export, clear, reset, then bring it all back.
  const backup = join(home, 'backup.json');
  await click(nav('Settings'));
  await answer('plugin:dialog|save', backup);
  await answer('plugin:dialog|open', backup);
  await click(dataButton('Export'));
  await see('Backup saved');
  assert.equal(JSON.parse(readFileSync(backup, 'utf8')).apps.length, 6);
  await toggle('Statistics');
  await click(dataButton('Activity history'));
  await click(button('Clear history'));
  await see('History cleared');
  assert.equal(manifest('vlc').launchCount, 0);
  await click(dataButton('Reset Contained'));
  await see('Export first');
  await click("//dialog//button[text()='Reset']");
  await see('Welcome to Contained');
  assert(existsSync(join(library, 'vlc/lib.bin')));
  await click(button('Start using Contained'));
  rmSync(join(library, 'keepassxc'), { recursive: true });
  await click(nav('Settings'));
  await click(dataButton('Import'));
  await click("//dialog//label[contains(.,'Replace')]/input");
  await shot('import');
  assert(await run("const d = document.querySelector('dialog'); return d.scrollWidth <= d.clientWidth"));
  await click("//dialog//button[text()='Import']");
  await see('Restored the details of 5 apps.');
  assert.equal(manifest('vlc').launchCount, launches);
  assert(settings().grid && !settings().statistics);
  const source = releases['/keepassxc.json'];
  delete releases['/keepassxc.json'];
  await click(button('Install 1 app'));
  await gone('Backup imported');
  await see('Backup imported'); // still missing, so it is offered again
  releases['/keepassxc.json'] = source;
  await click(button('Install 1 app'));
  await until('reinstall', () => manifest('keepassxc').version === '2.8.0');
  await until('saved details', () => manifest('keepassxc').args[0] === '--portable');
  await click("//button[@data-app='keepassxc']");

  // Help and About.
  await click(nav('Help'));
  await see('How do I add an app?');
  await shot('help');
  await click(button('Tutorials'));
  await see('Install your first app');
  await click(nav('About'));
  await see('Development build');
  await see('Unax Martinez Llorente (ChoiceZero)');
  await shot('about');
  await click(button('Licenses'));
  await click("//summary[span='react']");
  await see('Permission is hereby granted');
  await click(button('Privacy'));
  await see('What stays on your computer');
  await shot('privacy');

  // No text is cut off or pushes the layout wider, in any language.
  await click(nav('Settings'));
  for (const id of ['de', 'fr', 'pt', 'es', 'en']) {
    await language(id);
    await until(id, () => find(`//html[@lang='${id}']`));
    for (let page = 2; page <= 9; page += 1) {
      await click(`//nav/button[${page}]`);
      if (id === 'de' && page === 6) await shot('settings-german');
      const wide = await run(`return [...document.querySelectorAll('nav button, main, .scroll, .setting, button, h1')]
        .filter((e) => e.scrollWidth > e.clientWidth + 1 && !e.closest('.licenses') && !e.matches('.row-main, .tile-main'))
        .map((e) => e.className + ': ' + e.innerText.slice(0, 60))`);
      assert.deepEqual(wide, [], `${id}, page ${page}`);
    }
    await click("//nav/button[.//*[contains(@class,'lucide-settings')]]");
  }

  // A library on a drive that is not connected.
  renameSync(library, `${library} gone`);
  await toggle('Check for updates on start');
  await click(nav('Library'));
  await see('Library folder not found');
  await shot('missing-library');
  renameSync(`${library} gone`, library);
  await click(button('Try again'));
  await until('library', () => find(`//button[@data-app='vlc']`));

  // A broken screen offers a reload and a report.
  await answer('update_settings', { settings: { setupDone: true }, library: null });
  await click(button('List'));
  await see('This screen stopped working');
  await see('Report a bug');
  await shot('crash');
  await click(button('Reload'));
  await until('library', () => find(`//button[@data-app='vlc']`));
});
