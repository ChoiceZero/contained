import de from '../locales/de.json';
import en from '../locales/en.json';
import es from '../locales/es.json';
import fr from '../locales/fr.json';
import pt from '../locales/pt.json';

type Table = Record<string, string>;
/** `apps_one` and `apps_other` are used as `t('apps', { count })`. */
type Base<K> = K extends `${infer Name}_other` ? Name : K extends `${string}_one` ? never : K;
export type Key = Base<keyof typeof en.ui>;

const LOCALES: Record<string, { ui: Table; messages: Table }> = { en, es, de, pt, fr };
export const LANGUAGES = [
  { id: 'en', name: 'English' },
  { id: 'es', name: 'Español' },
  { id: 'de', name: 'Deutsch' },
  { id: 'pt', name: 'Português' },
  { id: 'fr', name: 'Français' },
];

let language = 'en';

/** `null` follows the system. Unknown languages fall back to English. */
export function setLanguage(choice: string | null): void {
  const wanted = (choice ?? globalThis.navigator?.language ?? 'en').split('-')[0];
  language = Object.hasOwn(LOCALES, wanted) ? wanted : 'en';
  if (globalThis.document) document.documentElement.lang = language;
}

export const locale = (): string => language;

export function t(key: Key, params: Record<string, string | number> = {}): string {
  const table = LOCALES[language].ui;
  const form = typeof params.count === 'number' ? new Intl.PluralRules(language).select(params.count) : 'other';
  const text = table[`${key}_${form}`] ?? table[`${key}_other`] ?? table[key];
  return text.replace(/\{(\w+)\}/g, (_, name: string) => {
    const value = params[name];
    return typeof value === 'number' ? value.toLocaleString(language) : value;
  });
}

const escape = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** Translates English text from the Rust side, matched by template: `Close {0} first`. */
export function translateMessage(message: string): string {
  for (const [template, translation] of Object.entries(LOCALES[language].messages)) {
    const pattern = template.split(/\{\d\}/).map(escape).join('([^]+?)');
    const match = new RegExp(`^${pattern}$`).exec(message);
    if (match) return translation.replace(/\{(\d)\}/g, (_, index: string) => match[Number(index) + 1]);
  }
  return message;
}
