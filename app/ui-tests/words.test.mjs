import assert from 'node:assert/strict';
import test from 'node:test';
import { isArabic, N, plural, setTexts, T } from '../ui/js/text.js';

test('English says what stands in the code', () => {
  setTexts(null);
  assert.equal(isArabic(), false);
  assert.equal(T('Install {0}?', 'Steam'), 'Install Steam?');
  assert.equal(T('{0} of {1} installed', 2, 5), '2 of 5 installed');
  assert.equal(N(1, '{0} app', '{0} apps'), '1 app');
  assert.equal(N(0, '{0} app', '{0} apps'), '0 apps');
});

test('a name with braces is not filled again, and a missing value stays visible', () => {
  setTexts(null);
  assert.equal(T('{0} and {1}', '{1}', 'b'), '{1} and b');
  assert.equal(T('{0} and {1}', 'a'), 'a and {1}');
});

test('Arabic has five forms for numbers', () => {
  const forms = [[0, 4], [1, 0], [2, 1], [3, 2], [10, 2], [11, 3], [99, 3], [100, 4], [102, 4], [103, 2], [111, 3], [200, 4]];
  for (const [count, form] of forms) assert.equal(plural(count), form, String(count));
});

test('Latin names keep their direction inside of Arabic', () => {
  setTexts({ texts: { 'Open {0}': 'فتح {0}' }, counts: { '{0} apps': ['واحد', 'اثنان', '{0} تطبيقات', '{0} تطبيقًا', '{0} تطبيق'] } });
  assert.equal(isArabic(), true);
  assert.equal(T('Open {0}', 'Steam'), 'فتح \u2068\u200ESteam\u200E\u2069');
  assert.equal(T('Open {0}', 'لعبة'), 'فتح \u2068لعبة\u2069');
  assert.equal(T('Not translated'), 'Not translated');
  assert.equal(N(2, '{0} app', '{0} apps'), 'اثنان');
  // A sentence that begins with a number would otherwise be laid out from the left.
  assert.equal(N(11, '{0} app', '{0} apps'), '\u200F11 تطبيقًا');
  setTexts(null);
});
