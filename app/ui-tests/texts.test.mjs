// Every text of the interface has its Arabic. Looks at the code itself, so that a new one cannot be forgotten.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';

const root = join(import.meta.dirname, '..');
const { texts, counts } = JSON.parse(readFileSync(join(root, '../core/src/language/arabic.json'), 'utf8'));
const files = (folder) => readdirSync(folder).flatMap((name) => {
  const path = join(folder, name);
  return statSync(path).isDirectory() ? files(path) : [path];
});

/** Only for the log, or a name that is the same in every language. */
const NOT_WORDS = /^(Tao Thread |NaRa Rust$|NaRa \{today\}|Scan \{|Segoe|\{|Asking the thread|Closing a page$|(Hiding|Moving|Restoring|Changing|Setting) the |The (button for minimising|window could not|quick search could not)|The setup ended)/;

const plain = (text) => text.replace(/\\n/g, '\n').replace(/\\(['"\\])/g, '$1');

function code(path) {
  const text = readFileSync(path, 'utf8').split('#[cfg(test)]')[0];
  return text.split('\n').filter((line) => !/^\s*(\/\/|\*|\/\*)/.test(line) && !/log::|format_args|show_error|try_to\(|Error\(|console\./.test(line)).join('\n');
}

for (const [folder, literal] of [['src', /"((?:[^"\\]|\\.)*)"/g], ['ui/js', /'((?:[^'\\\n]|\\.)*)'|"((?:[^"\\\n]|\\.)*)"/g]]) {
  test(`what ${folder} says can be said in Arabic`, () => {
    const missing = [];
    let count = 0;
    for (const path of files(join(root, folder))) {
      const all = [...code(path).matchAll(literal)].map((found) => plain(found[1] ?? found[2] ?? ''));
      all.forEach((text, at) => {
        // Sentences and labels. Names of settings, keys and signs are single words, and asked for below.
        if (!/^[A-Z“{]/.test(text) || !/[a-z].* .*[a-z}]|[a-z]…$/.test(text) || (NOT_WORDS.test(text) && !/^\{\d/.test(text))) return;
        count++;
        // The form for one stands right before the form for many, which is the key.
        if (!(text in texts) && !(text in counts) && !(all[at + 1] in counts)) missing.push(`${path}: ${text}`);
      });
    }
    assert.deepEqual(missing, []);
    assert.ok(count > 80, `only ${count} texts were found`);
  });
}

test('single words that are asked for by name are there too', () => {
  const missing = [];
  for (const path of files(join(root, 'ui/js'))) {
    for (const [, one, other] of code(path).matchAll(/\bT\(\s*(?:'((?:[^'\\]|\\.)*)'|"((?:[^"\\]|\\.)*)")/g)) {
      const text = plain(one ?? other);
      if (!(text in texts)) missing.push(`${path}: ${text}`);
    }
  }
  assert.deepEqual(missing, []);
});
