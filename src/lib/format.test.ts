import { expect, test } from 'vitest';
import { formatBytes, joinArgs, launchesPerDay, plain, splitArgs } from './format';

test('formats sizes', () => {
  expect([0, 512, 1536, 150 * 1024 ** 2].map(formatBytes)).toEqual(['0 B', '512 B', '1.5 KB', '150 MB']);
});

test('launch arguments survive a round trip', () => {
  const args = ['--home', 'My Data/x', '-v', '--at=My Data/x', '{"a":1}', 'say "hi" now', '"quoted"', 'x="y z"', 'a"b c', '"'];
  expect(splitArgs(joinArgs(args))).toEqual(args);
  expect(joinArgs(args.slice(0, 5))).toBe('--home "My Data/x" -v "--at=My Data/x" {"a":1}');
});

test('quotes also work after a name', () => {
  expect(splitArgs('--at="My Data/x" -v  "C:\\My Dir\\"')).toEqual(['--at=My Data/x', '-v', 'C:\\My Dir\\']);
});

test('counts launches per day, including empty days', () => {
  const today = new Date(2026, 2, 2, 15);
  const at = (month: number, day: number) => new Date(2026, month, day, 9).toISOString();
  const events = [
    { kind: 'launched', timestamp: at(2, 2) },
    { kind: 'launched', timestamp: at(2, 2) },
    { kind: 'installed', timestamp: at(2, 1) },
    { kind: 'launched', timestamp: at(1, 28) },
  ];
  expect(launchesPerDay(events, 3, today).map((day) => day.count)).toEqual([1, 0, 2]);
});

test('release notes lose markup but no content', () => {
  expect(plain('Guide: <https://example.com/a>')).toBe('Guide: https://example.com/a');
  expect(plain('Use `std::vector<int>` and **[docs](https://x.y)**<br>')).toBe('Use std::vector<int> and docs');
  expect(plain('1 < 2 > 0')).toBe('1 < 2 > 0');
  expect(plain('See [`--help`](https://x.y) and `[a](b)`')).toBe('See --help and [a](b)');
  expect(plain('Fixed<!-- see `#12` --> <a title="`x`">bug</a>')).toBe('Fixed bug');
});
