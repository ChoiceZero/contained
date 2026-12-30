// package.json is the one place for these facts.
import { author, funding, repository } from '../../package.json';

export const ABOUT = { developer: author, sponsor: funding, repository };

/** Opens the bug form prefilled. It holds no paths, names or messages, because issues are public. */
export function bugReportUrl(version: string, os: string, what = ''): string {
  const fields = new URLSearchParams({ template: 'bug.yml', version, os, what });
  return `${repository}/issues/new?${fields}`;
}
