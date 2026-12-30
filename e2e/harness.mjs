// Drives the real app through WebKitWebDriver in a throwaway home folder (Linux only).
// Usage: node e2e/<test>.mjs [screenshot folder]   Needs DISPLAY, WebKitWebDriver and a debug build.
import { execFileSync, spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, truncateSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';

const shots = process.argv[2] && resolve(process.argv[2]);
const binary = resolve(process.env.APP ?? 'target/debug/contained');
const root = mkdtempSync(join(tmpdir(), 'contained-e2e-'));
export const home = join(root, 'home');
export const library = join(home, 'Contained Library');
export const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const MB = 1024 ** 2;

export function put(path, content = '', mode = 0o644) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content, { mode });
}
function blob(path, bytes) {
  put(path);
  truncateSync(path, bytes); // sparse
}
const ago = (hours) => new Date(Date.now() - hours * 3_600_000).toISOString();

// --- release server ---------------------------------------------------------
export const releases = {};
export function release(app, version, files) {
  const dir = join(root, 'build', `${app}-${version}`);
  for (const [name, body] of Object.entries(files)) put(join(dir, name), body, 0o755);
  const file = `${app}-${version}.tar.xz`;
  execFileSync('tar', ['-cJf', join(root, file), '-C', dirname(dir), `${app}-${version}`]);
  const body = readFileSync(join(root, file));
  releases[`/${file}`] = body;
  releases[`/${app}.json`] = JSON.stringify({
    version,
    url: `${origin}/${file}`,
    sha256: createHash('sha256').update(body).digest('hex'),
    notes: `Changes in ${version}\n\n- Faster startup\n- Fixes a crash when the profile folder is read-only`,
  });
}
const server = createServer((request, response) => {
  const body = releases[request.url];
  response.writeHead(body ? 200 : 404).end(body);
});
await new Promise((done) => server.listen(0, '127.0.0.1', done));
export const origin = `http://127.0.0.1:${server.address().port}`;

// --- library fixture --------------------------------------------------------
const events = [];
function app(id, name, version, category, color, launches, sizes, updates = false) {
  const folder = join(library, id);
  put(join(folder, id), '#!/bin/sh\necho "$@" > launched.txt\n', 0o755);
  blob(join(folder, 'lib.bin'), sizes[0] * MB);
  if (sizes[1]) blob(join(folder, 'data/profile.db'), sizes[1] * MB);
  if (sizes[2]) blob(join(home, '.config', id, 'state.db'), sizes[2] * MB);
  if (sizes[3]) blob(join(home, '.cache', id, 'cache.bin'), sizes[3] * MB);
  launches.forEach((hours, n) =>
    events.push({ id: `${id}-${n}`, kind: 'launched', appId: id, appName: name, message: `Launched ${name}`, timestamp: ago(hours) }),
  );
  const updateSource = updates ? { kind: 'manifest', url: `${origin}/${id}.json` } : null;
  put(
    join(folder, '.contained/app.json'),
    JSON.stringify({
      id, name, version, category, color, updateSource,
      executable: id, args: ['--portable'], dataPaths: ['data'], addedAt: ago(900), updatedAt: ago(300),
      lastLaunchedAt: launches.length ? ago(launches[0]) : null, launchCount: launches.length,
    }),
  );
}
const spread = (start, step, count) => Array.from({ length: count }, (_, n) => start + n * step + (n % 3) * 7);
app('obsidian', 'Obsidian', '1.8.2', 'Productivity', '#7c6cf6', spread(2, 19, 16), [286, 48, 84, 33], true);
app('libreoffice', 'LibreOffice', '25.2.5', 'Productivity', '#0f8a6d', spread(52, 60, 4), [812, 24, 31, 0]);
app('keepassxc', 'KeePassXC', '2.7.9', 'Security', '#3f9142', spread(26, 31, 9), [68, 3, 0, 0], true);
app('gimp', 'GIMP', '3.0.4', 'Graphics', '#8a6f4d', spread(120, 45, 3), [540, 86, 62, 210]);
app('vlc', 'VLC', '3.0.21', 'Media', '#d9730d', spread(5, 23, 13), [178, 2, 4, 12]);
app('syncthing', 'Syncthing', '1.29.6', 'Utilities', '#0891d1', spread(70, 80, 3), [42, 18, 0, 0], true);
release('obsidian', '1.9.0', { obsidian: '#!/bin/sh\n' });
release('keepassxc', '2.8.0', { keepassxc: '#!/bin/sh\n' });
release('syncthing', '1.29.6', { syncthing: '#!/bin/sh\n' });
release('sample-tool', '1.0.0', { 'sample-tool': '#!/bin/sh\necho one > version.txt\n', 'old-library.so': 'x' });
events.sort((a, b) => b.timestamp.localeCompare(a.timestamp));
export const dataDir = join(home, '.local/share/io.github.choicezero.contained');
put(join(dataDir, 'events.json'), JSON.stringify(events));
put(join(library, 'Krita-5.2.9/krita.sh'), '#!/bin/sh\n', 0o755);
blob(join(library, 'Krita-5.2.9/data/brushes.bin'), 12 * MB);
blob(join(home, '.config/krita/kritarc'), 2 * MB);

// --- WebDriver --------------------------------------------------------------
const env = { ...process.env, HOME: home, LANG: 'en_US.UTF-8', LANGUAGE: 'en', GDK_BACKEND: 'x11', TAURI_AUTOMATION: 'true', TAURI_WEBVIEW_AUTOMATION: 'true' };
for (const name of ['WAYLAND_DISPLAY', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME', 'LC_ALL', 'LC_MESSAGES']) delete env[name];
const port = 4400 + (process.pid % 500);
const driver = spawn('WebKitWebDriver', [`--port=${port}`], { env, stdio: 'inherit' });

let session = '';
export async function call(method, path, body) {
  const response = await fetch(`http://127.0.0.1:${port}${session}${path}`, {
    method,
    body: body && JSON.stringify(body),
  });
  const { value } = await response.json();
  if (!response.ok) throw new Error(`${path}: ${value.error} ${value.message}`);
  return value;
}
export async function until(what, check) {
  let last;
  for (const end = Date.now() + 15_000; Date.now() < end; await sleep(100)) {
    try {
      const value = await check();
      if (value) return value;
    } catch (error) {
      last = error;
    }
  }
  throw new Error(`Timed out waiting for ${what}. ${last ?? ''}\n${await text().catch(() => '')}`);
}
export const find = async (xpath) => Object.values(await call('POST', '/element', { using: 'xpath', value: xpath }))[0];
export const click = (xpath) => until(xpath, async () => (await call('POST', `/element/${await find(xpath)}/click`, {}), true));
export const type = async (xpath, value) => {
  const id = await until(xpath, () => find(xpath));
  await call('POST', `/element/${id}/clear`, {});
  await call('POST', `/element/${id}/value`, { text: value });
};
export const button = (label) => `//button[normalize-space(.)='${label}' or @aria-label='${label}']`;
export const nav = (label) => `//nav/button[starts-with(normalize-space(.),'${label}')]`;
export const row = (name) => `//div[contains(@class,'row')]/button[.//span[text()='${name}']]`;
export const run = (script, ...args) => call('POST', '/execute/sync', { script, args });
export const text = () => run('return document.body.innerText');
export const see = (value) => until(`text "${value}"`, async () => (await text()).includes(value));
export const gone = (value) => until(`no text "${value}"`, async () => !(await text()).includes(value));
export async function shot(name) {
  if (!shots) return;
  await run("document.querySelector('.toast button')?.click()");
  await sleep(350);
  put(join(shots, `${name}.png`), Buffer.from(await call('GET', '/screenshot'), 'base64'));
}
export const manifest = (id) => JSON.parse(readFileSync(join(library, id, '.contained/app.json'), 'utf8'));


/** Starts the app, runs the test and cleans up. */
export async function test(steps) {
  try {
    await until('WebKitWebDriver', () => fetch(`http://127.0.0.1:${port}/status`).then((r) => r.ok));
    const created = await call('POST', '/session', {
      capabilities: { alwaysMatch: { 'webkitgtk:browserOptions': { binary } } },
    });
    session = `/session/${created.sessionId}`;
    await steps();
    console.log(`${process.argv[1]} passed`);
  } catch (error) {
    if (shots) await shot('failure').catch(() => {});
    throw error;
  } finally {
    if (session) await call('DELETE', '', undefined).catch(() => {});
    driver.kill();
    server.close();
    // The app may still write for a moment after its window closes.
    rmSync(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  }
}
