// Writes THIRD-PARTY-NOTICES.txt: every crate that ends up in the program, with the licence it brings along.
//   node tools/notices.mjs <file>
// Same texts are written once, with the crates they belong to.

import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const TARGET = 'x86_64-pc-windows-msvc';
const LICENCE = /^(licen[cs]e|copying|notice|unlicense)/i;
const LINE = '='.repeat(100);

const data = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', TARGET], { encoding: 'utf8', maxBuffer: 1 << 28 }));
const packages = new Map(data.packages.map((one) => [one.id, one]));
const nodes = new Map(data.resolve.nodes.map((one) => [one.id, one]));

// Only what is linked into the program. What is needed for building or testing stays on the PC of whoever builds it.
const used = new Set();
const queue = data.packages.filter((one) => one.name === 'nara').map((one) => one.id);
while (queue.length) {
  const id = queue.pop();
  if (used.has(id)) continue;
  used.add(id);
  for (const { pkg, dep_kinds: kinds } of nodes.get(id).deps) if (kinds.some(({ kind }) => kind === null)) queue.push(pkg);
}

const texts = new Map();
const without = [];
for (const id of used) {
  const { name, version, license, manifest_path: manifest, source, repository } = packages.get(id);
  if (!source) continue;
  const folder = dirname(manifest);
  const files = readdirSync(folder, { withFileTypes: true }).filter((one) => one.isFile() && LICENCE.test(one.name)).map((one) => one.name).sort();
  const about = `${name} ${version} (${license ?? 'see below'})`;
  if (!files.length) without.push(`${about}${repository ? `  ${repository}` : ''}`);
  for (const file of files) {
    const text = readFileSync(join(folder, file), 'utf8').replace(/\r\n?/g, '\n').trim();
    const key = text.replace(/\s+/g, ' ');
    if (!texts.has(key)) texts.set(key, { text, of: new Set() });
    texts.get(key).of.add(about);
  }
}

const fixed = readFileSync(new URL('./notices-fixed.txt', import.meta.url), 'utf8').replace(/\r\n/g, '\n').trim();
const parts = [
  'THIRD-PARTY NOTICES FOR NaRa\n\nNaRa is distributed together with the components below. Each belongs to its owner and is covered by its own terms.\nThey apply to these components only, not to NaRa itself, which is under the MIT License (LICENSE.txt).\n\nThe names and icons of the apps in "Get apps" and "Packs" belong to their makers and are not covered by the license of NaRa.',
  fixed,
  ...[...texts.values()].map(({ text, of }) => `${LINE}\n${[...of].sort().join('\n')}\n${LINE}\n\n${text}`),
  `${LINE}\nThese bring no text of their own. The licence each names is among those above.\n${LINE}\n\n${without.sort().join('\n')}`,
];
writeFileSync(process.argv[2], `${parts.join('\n\n')}\n`.replace(/\n/g, '\r\n'));
console.log(`${used.size} components, ${texts.size} texts, ${without.length} without one`);
