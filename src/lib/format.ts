import { locale, t } from './i18n';

export function formatBytes(bytes: number): string {
  if (!(bytes > 0)) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  const exponent = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / 1024 ** exponent;
  const text = value.toLocaleString(locale(), { maximumFractionDigits: value < 100 ? 1 : 0 });
  return `${text} ${units[exponent]}`;
}

export function relativeTime(iso: string | null | undefined, now = Date.now()): string {
  const then = new Date(iso ?? NaN).getTime();
  if (Number.isNaN(then)) return t('time.never');
  const minutes = Math.floor(Math.max(0, now - then) / 60_000);
  if (minutes < 1) return t('time.now');
  const format = new Intl.RelativeTimeFormat(locale(), { style: 'narrow' });
  const steps = [
    ['year', 525_600],
    ['month', 43_200],
    ['day', 1440],
    ['hour', 60],
    ['minute', 1],
  ] as const;
  const [unit, size] = steps.find(([, length]) => minutes >= length)!;
  return format.format(-Math.floor(minutes / size), unit);
}

export function formatDate(iso: string, withYear = true): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleDateString(locale(), {
    month: 'short',
    day: 'numeric',
    ...(withYear ? { year: 'numeric' } : {}),
  });
}

export function glyphFor(icon: string, name: string): string {
  const trimmed = (icon ?? '').trim();
  const chars = Array.from(trimmed);
  if (chars.length > 0 && chars.length <= 3) return trimmed;
  const first = Array.from(name.trim())[0] ?? '?';
  return first.toUpperCase();
}

function dayKey(date: Date): string {
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, '0');
  const day = String(date.getDate()).padStart(2, '0');
  return `${year}-${month}-${day}`;
}

/** Splits a command line on spaces, keeping `"quoted parts"` and `--name="quoted parts"` together. */
export function splitArgs(text: string): string[] {
  // Inside quotes, two quotes stand for one.
  return (text.match(/(?:[^\s"=]+=)?"(?:[^"]|"")*"|\S+/g) ?? []).map((part) =>
    part.replace(/^([^\s"=]+=)?"([^]*)"$/, (_, name = '', value) => name + value.replaceAll('""', '"')),
  );
}

export function joinArgs(args: string[]): string {
  return args
    .map((arg) => {
      const read = splitArgs(arg);
      return read.length === 1 && read[0] === arg ? arg : `"${arg.replaceAll('"', '""')}"`;
    })
    .join(' ');
}

/** Launches per local day, oldest first, ending today. */
export function launchesPerDay(
  events: { kind: string; timestamp: string }[],
  days: number,
  today = new Date(),
): { day: string; date: Date; count: number }[] {
  const counts = new Map<string, number>();
  for (const event of events) {
    if (event.kind !== 'launched') continue;
    const key = dayKey(new Date(event.timestamp));
    counts.set(key, (counts.get(key) ?? 0) + 1);
  }
  return Array.from({ length: days }, (_, index) => {
    const date = new Date(today.getFullYear(), today.getMonth(), today.getDate() - (days - 1 - index));
    const day = dayKey(date);
    return { day, date, count: counts.get(day) ?? 0 };
  });
}

/** One line of Markdown as plain text. Code and `<https://...>` links keep their content. */
export function plain(line: string): string {
  // Code steps aside first: markup may surround it, but nothing inside it is markup.
  const code: string[] = [];
  return line
    .replace(/`([^`]+)`/g, (_, text: string) => `\0${code.push(text) - 1}\0`)
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/<((?:https?:\/\/|mailto:)[^>\s]+)>/g, '$1')
    .replace(/<!--.*?-->|<\/?[a-z][^>]*>/gi, '')
    .replace(/\*\*|__|`/g, '')
    .replace(/\0(\d+)\0/g, (_, index: string) => code[Number(index)] ?? '');
}
