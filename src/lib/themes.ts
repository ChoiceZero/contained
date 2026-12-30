export interface ThemeMeta {
  id: string;
  name: string;
  description: string;
  kind: 'dark' | 'light';
  swatch: [string, string, string];
}

export const THEMES: ThemeMeta[] = [
  {
    id: 'midnight',
    name: 'Midnight',
    description: 'Deep neutral dark with a soft violet accent',
    kind: 'dark',
    swatch: ['#0d0e11', '#6e6ade', '#e8e9ed'],
  },
  {
    id: 'graphite',
    name: 'Graphite',
    description: 'Low-contrast monochrome for long sessions',
    kind: 'dark',
    swatch: ['#121212', '#d4d4d8', '#f4f4f5'],
  },
  {
    id: 'fjord',
    name: 'Fjord',
    description: 'Cool blue-black with arctic highlights',
    kind: 'dark',
    swatch: ['#0f1722', '#38bdf8', '#e2e8f0'],
  },
  {
    id: 'ember',
    name: 'Ember',
    description: 'Warm charcoal and copper for late nights',
    kind: 'dark',
    swatch: ['#171210', '#f97316', '#f5ebe6'],
  },
  {
    id: 'daylight',
    name: 'Daylight',
    description: 'Crisp paper-white theme for bright rooms',
    kind: 'light',
    swatch: ['#f7f7f8', '#5b5bd6', '#1c1d21'],
  },
];

export const ACCENT_SWATCHES: Array<{ name: string; value: string }> = [
  { name: 'Violet', value: '#6e6ade' },
  { name: 'Blue', value: '#3b82f6' },
  { name: 'Teal', value: '#14b8a6' },
  { name: 'Green', value: '#22c55e' },
  { name: 'Amber', value: '#f59e0b' },
  { name: 'Rose', value: '#f43f5e' },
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
