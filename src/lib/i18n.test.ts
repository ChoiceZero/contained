import { afterEach, expect, test } from 'vitest';
import { repository } from '../../package.json';
import { LANGUAGES, setLanguage, t, translateMessage } from './i18n';

type Locale = { ui: Record<string, string>; messages: Record<string, string> };
const locales = import.meta.glob<Locale>('../locales/*.json', { import: 'default', eager: true });
const read = (id: string) => locales[`../locales/${id}.json`];
const rust = Object.values(
  import.meta.glob<string>(['../../crates/contained-core/src/*.rs', '../../src-tauri/src/*.rs'], {
    query: '?raw',
    import: 'default',
    eager: true,
  }),
).join('\n');
const others = LANGUAGES.filter((language) => language.id !== 'en').map((language) => language.id);
const holes = (text: string) => (text.match(/\{\w+\}/g) ?? []).sort();

afterEach(() => setLanguage('en'));

test.each(others)('%s has every text with the same placeholders', (id) => {
  const en = read('en').ui;
  const other = read(id);
  expect(Object.keys(other.ui).sort()).toEqual(Object.keys(en).sort());
  for (const [key, text] of Object.entries(en)) expect(holes(other.ui[key]), key).toEqual(holes(text));
  expect(Object.keys(other.messages)).toEqual(Object.keys(read(others[0]).messages));
  for (const [english, text] of Object.entries(other.messages)) expect(holes(text), english).toEqual(holes(english));
});

test('translated messages still exist in the Rust code', () => {
  const plain = (text: string) => text.replace(/\{[^}"]*\}/g, '{}');
  const source = plain(rust);
  for (const english of Object.keys(read('es').messages)) expect(source).toContain(plain(english));
});

test('the self-update check asks the repository in package.json', () => {
  const slug = /APP_REPO: &str = "([^"]+)"/.exec(rust)?.[1];
  expect(repository).toBe(`https://github.com/${slug}`);
});

test('fills in values, plurals and messages from the core', () => {
  setLanguage('es');
  expect(t('apps', { count: 1 })).toBe('1 app');
  expect(t('app.launchName', { name: 'Krita' })).toBe('Iniciar Krita');
  expect(translateMessage('Close Krita first')).toBe('Cierra Krita primero');
  expect(translateMessage('Updated Zed from v1.0 to v2.0')).toBe('Zed actualizado de v1.0 a v2.0');
  expect(translateMessage('Something new')).toBe('Something new');
});

test('an unknown language falls back to English', () => {
  for (const id of ['xx', 'constructor', '__proto__']) {
    setLanguage(id);
    expect(t('nav.library')).toBe('Library');
  }
});
