// Everyday use: launch, install, update, storage, edit, delete.
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import {
  button, click, dataDir, find, gone, home, library, manifest, nav, origin, put, release, releases, row, see, shot,
  test, type, until,
} from './harness.mjs';

put(join(dataDir, 'settings.json'), '{}');
await test(async () => {
  // Starting the app checks sources on its own.
  await see('1.9.0 available');
  await click(row('Obsidian'));
  await see('Stored data');
  await shot('library');

  // Launch runs the executable inside its folder with its arguments.
  await click(button('Launch Obsidian'));
  await until('launch', () => readFileSync(join(library, 'obsidian/launched.txt'), 'utf8') === '--portable\n');
  await until('launch count', () => manifest('obsidian').launchCount === 17);

  await click(nav('Updates'));
  await click("//article[1]//summary");
  await shot('updates');
  await click(nav('Storage'));
  await click("//details[.//span[text()='GIMP']]/summary");
  await shot('storage');
  await click(nav('Statistics'));
  await shot('statistics');

  // The command palette launches by keyboard.
  await click(nav('Search'));
  await type("//input[@role='combobox']", 'l');
  await shot('command-palette');
  await type("//input[@role='combobox']", 'vlc\uE007');
  await until('palette launch', () => existsSync(join(library, 'vlc/launched.txt')));

  // Clear one outside location, leave the other alone.
  await click(nav('Storage'));
  await click("//details[.//span[text()='GIMP']]/summary");
  await click(button('Clear ~/.cache/gimp'));
  await click(button('Clear data'));
  await see('Cleared ~/.cache/gimp');
  assert(!existsSync(join(home, '.cache/gimp')) && existsSync(join(home, '.config/gimp')));

  // Set up a folder that was dropped into the library.
  await click(nav('Library'));
  await click(button('Krita-5.2.9'));
  await see('~/.config/krita');
  await shot('add-folder');
  await click(button('Add to library'));
  await click(row('Krita'));
  assert.equal(manifest('Krita-5.2.9').version, '5.2.9');

  // Install a new app from a release source, then update it.
  await click(nav('Add app'));
  await type("//input[contains(@placeholder,'github.com')]", `${origin}/sample-tool.json`);
  await click(button('Look up'));
  await see('sample tool 1.0.0');
  await shot('add-release');
  await click(button('Install'));
  await click(row('sample tool'));
  const tool = join(library, 'sample-tool');
  put(join(tool, 'settings.ini'), 'mine');
  release('sample-tool', '1.1.0', { 'sample-tool': '#!/bin/sh\necho two > version.txt\n' });
  await click(nav('Updates'));
  await click(button('Check now'));
  await click("//article[.//h2[text()='sample tool']]//button[text()='Update']");
  await see('Updated sample tool');
  assert.equal(manifest('sample-tool').version, '1.1.0');
  assert.equal(readFileSync(join(tool, 'settings.ini'), 'utf8'), 'mine');
  assert(!existsSync(join(tool, 'old-library.so')));

  // A release that does not match its checksum never reaches the library.
  release('sample-tool', '1.2.0', { 'sample-tool': 'bad' });
  releases['/sample-tool-1.2.0.tar.xz'] = Buffer.from('tampered');
  await click(button('Check now'));
  await click("//article[.//h2[text()='sample tool']]//button[text()='Update']");
  await see('Checksum mismatch');
  assert.equal(manifest('sample-tool').version, '1.1.0');
  await click(button('Dismiss'));

  // Edit, hide, unhide, delete.
  await click(nav('Library'));
  await click(row('sample tool'));
  await click(button('Edit'));
  await type("//dialog//label[span='Name']/input", 'Sample');
  await click(button('Save'));
  await click(row('Sample'));
  await click(button('Hide'));
  await see('Sample hidden');
  await click(nav('Hidden'));
  await click(row('Sample'));
  await click(button('Unhide'));
  await see('Nothing hidden');
  await click(nav('Library'));
  await click(row('Obsidian'));
  await click(button('Delete'));
  await see('Also delete data outside the folder');
  await shot('delete');
  await click("//dialog//label[contains(.,'~/.cache/obsidian')]/input");
  await click(button('Delete app'));
  await gone('Obsidian\n');
  assert(!existsSync(join(library, 'obsidian')) && !existsSync(join(home, '.cache/obsidian')));
  assert(existsSync(join(home, '.config/obsidian')));

  // Themes apply at once and persist.
  await click(nav('Settings'));
  for (const theme of ['Daylight', 'Fjord', 'Ember', 'Graphite']) {
    await click(`//button[@role='radio' and contains(.,'${theme}')]`);
    await until(theme, async () => (await find(`//html[@data-theme='${theme.toLowerCase()}']`)));
    if (theme === 'Daylight') {
      await gone('Saving');
      await shot('settings-daylight');
      await click(nav('Library'));
      await click(row('GIMP'));
      await shot('library-daylight');
      await click(nav('Settings'));
    }
  }
  const saved = join(dataDir, 'settings.json');
  await until('saved theme', () => JSON.parse(readFileSync(saved, 'utf8')).theme === 'graphite');
});
