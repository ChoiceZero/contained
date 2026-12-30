import type { Key } from './i18n';

export interface ThemeMeta {
  id: string;
  name: string;
  kind: 'dark' | 'light';
  swatch: [string, string, string];
}

export const THEMES: ThemeMeta[] = [
  {
    id: 'midnight',
    name: 'Midnight',
    kind: 'dark',
    swatch: ['#0d0e11', '#6e6ade', '#e8e9ed'],
  },
  {
    id: 'graphite',
    name: 'Graphite',
    kind: 'dark',
    swatch: ['#121212', '#d4d4d8', '#f4f4f5'],
  },
  {
    id: 'fjord',
    name: 'Fjord',
    kind: 'dark',
    swatch: ['#0f1722', '#38bdf8', '#e2e8f0'],
  },
  {
    id: 'ember',
    name: 'Ember',
    kind: 'dark',
    swatch: ['#171210', '#f97316', '#f5ebe6'],
  },
  {
    id: 'daylight',
    name: 'Daylight',
    kind: 'light',
    swatch: ['#f7f7f8', '#5b5bd6', '#1c1d21'],
  },
];

export const ACCENT_SWATCHES: Array<{ name: Key; value: string }> = [
  { name: 'color.violet', value: '#6e6ade' },
  { name: 'color.blue', value: '#3b82f6' },
  { name: 'color.teal', value: '#14b8a6' },
  { name: 'color.green', value: '#22c55e' },
  { name: 'color.amber', value: '#f59e0b' },
  { name: 'color.rose', value: '#f43f5e' },
];

function hexToRgb(hex: string): [number, number, number] | null {
  const clean = hex.trim().replace(/^#/, '');
  const full =
    clean.length === 3
      ? clean
          .split('')
          .map((char) => char + char)
          .join('')
      : clean;
  if (!/^[0-9a-fA-F]{6}$/.test(full)) return null;
  return [parseInt(full.slice(0, 2), 16), parseInt(full.slice(2, 4), 16), parseInt(full.slice(4, 6), 16)];
}

export function readableOn(hex: string): string {
  const rgb = hexToRgb(hex);
  if (!rgb) return '#ffffff';
  const [r, g, b] = rgb.map((value) => {
    const channel = value / 255;
    return channel <= 0.03928 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
  });
  const luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  return luminance > 0.45 ? '#0b0b0d' : '#ffffff';
}

export function applyAppearance(theme: string, accent: string | null): void {
  const root = document.documentElement;
  root.dataset.theme = THEMES.some((item) => item.id === theme) ? theme : 'midnight';
  if (accent) {
    root.style.setProperty('--accent', accent);
    root.style.setProperty('--accent-fg', readableOn(accent));
  } else {
    root.style.removeProperty('--accent');
    root.style.removeProperty('--accent-fg');
  }
}
