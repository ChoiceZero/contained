// Collects the license texts of everything that ships in the app into src/generated/licenses.json.
// Runs before every build, because the list changes with the dependencies.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const texts = [];
const packages = [];
function add(name, version, license, folder, authors = []) {
  const files = readdirSync(folder)
    .filter((file) => /^(licen[cs]e|copying|notice|unlicense)/i.test(file))
    .sort();
  let found = files.map((file) => {
    try {
      return readFileSync(join(folder, file), 'utf8').trim();
    } catch {
      return ''; // a folder with that name
    }
  }).filter(Boolean);
  if (found.length === 0) found = [`${name} is licensed under ${license}.${authors.length ? `\n\nAuthors: ${authors.join(', ')}` : ''}`];
  packages.push({
    name,
    version,
    license,
    texts: found.map((text) => {
      const known = texts.indexOf(text);
      return known >= 0 ? known : texts.push(text) - 1;
    }),
    bare: files.length === 0,
  });
}

// npm: runtime dependencies and what they need.
const seen = new Set();
function npm(name) {
  const folder = join('node_modules', name);
  if (seen.has(name) || !existsSync(folder)) return;
  seen.add(name);
  const manifest = JSON.parse(readFileSync(join(folder, 'package.json'), 'utf8'));
  add(name, manifest.version, manifest.license, folder);
  Object.keys(manifest.dependencies ?? {}).forEach(npm);
}
Object.keys(JSON.parse(readFileSync('package.json', 'utf8')).dependencies).forEach(npm);

// Rust: normal dependencies of the app on this platform, not build or test tools.
const host = /host: (.*)/.exec(execFileSync('rustc', ['-vV'], { encoding: 'utf8' }))[1];
const metadata = JSON.parse(
  execFileSync('cargo', ['metadata', '--format-version=1', '--locked', '--filter-platform', host], {
    encoding: 'utf8',
    maxBuffer: 256 * 1024 * 1024,
  }),
);
const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
const crates = new Map(metadata.packages.map((item) => [item.id, item]));
const used = new Set();
const queue = metadata.packages.filter((item) => item.name === 'contained').map((item) => item.id);
while (queue.length) {
  const id = queue.pop();
  if (used.has(id)) continue;
  used.add(id);
  for (const dep of nodes.get(id).deps) if (dep.dep_kinds.some((kind) => kind.kind === null)) queue.push(dep.pkg);
}
for (const id of used) {
  const item = crates.get(id);
  if (item.source) add(item.name, item.version, item.license ?? 'unknown', dirname(item.manifest_path), item.authors);
}

packages.sort((a, b) => a.name.localeCompare(b.name));
const bare = packages.filter((item) => item.bare).map((item) => item.name);
mkdirSync('src/generated', { recursive: true });
writeFileSync(
  'src/generated/licenses.json',
  JSON.stringify({ packages: packages.map(({ bare: _, ...item }) => item), texts }),
);
console.log(`licenses: ${packages.length} packages, ${texts.length} texts, ${bare.length} without a license file`);
if (process.argv.includes('--list')) console.log(bare.join(' '), new Set(packages.map((item) => item.license)));
