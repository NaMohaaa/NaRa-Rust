// The quick search: a box over everything else, for opening an app with a few keys.

import { call, hear, on } from './bridge.js';
import { calmly, glyph, h, keyed, say } from './dom.js';
import { light, setVisible } from './fire.js';
import { appIcon, marked, refreshIcon, tint } from './icons.js';
import { state } from './state.js';
import { setTexts, T } from './text.js';
import { dress } from './theme.js';

const PAGE = 6;
let chosen = 0;
let answered = null;

const input = h('input', { type: 'text', spellcheck: false, autocomplete: 'off', dir: 'auto', role: 'combobox', 'aria-expanded': 'true', 'aria-controls': 'found', 'aria-autocomplete': 'list' });
const list = h('div.found', { id: 'found', role: 'listbox' });
const caption = h('span', { role: 'status', dir: 'auto' });

const rows = () => [...list.children];

function choose(at, scrolls = true) {
  const all = rows();
  chosen = Math.max(0, Math.min(all.length - 1, at));
  all.forEach((row, index) => row.setAttribute('aria-selected', String(index === chosen)));
  const row = all[chosen];
  if (!row) {
    input.removeAttribute('aria-activedescendant');
    return;
  }
  input.setAttribute('aria-activedescendant', row.id);
  tint(row, row);
  if (scrolls) row.scrollIntoView({ block: 'nearest' });
}

function makeRow() {
  const icon = h('span.lift');
  const name = h('span.name', { dir: 'auto' });
  const about = h('span.about', { dir: 'auto' });
  const row = h('div.line', { role: 'option' }, icon, h('span.two', {}, name, about));
  row.parts = { icon, name, about };
  row.addEventListener('pointermove', () => choose(rows().indexOf(row), false));
  row.addEventListener('click', (event) => launch(event.ctrlKey));
  return row;
}

async function find() {
  const text = input.value;
  const answer = await call('quick_find', { text });
  if (!answer || input.value !== text) return;
  keyed(list, answer.apps, ([app]) => app.id, makeRow, (row, [app, parts], at) => {
    const { icon, name, about } = row.parts;
    row.id = `found-${at}`;
    if (icon.firstChild) refreshIcon(icon.firstChild, app);
    else icon.append(appIcon(app, 32));
    marked(name, app.name, parts);
    say(about, app.about);
  });
  say(caption, answer.caption);
  choose(answered === text ? chosen : 0);
  answered = text;
}

const later = calmly(find, 15);

async function launch(asAdmin) {
  // Typed faster than the answer came.
  if (answered !== input.value) {
    later.stop();
    await find();
  }
  const id = rows()[chosen]?.dataset.key;
  if (id) call('quick_launch', { id, asAdmin });
}

function keys(event) {
  const all = rows().length;
  const steps = {
    ArrowDown: () => choose(chosen + 1 >= all ? 0 : chosen + 1),
    ArrowUp: () => choose(chosen <= 0 ? all - 1 : chosen - 1),
    PageDown: () => choose(chosen + PAGE),
    PageUp: () => choose(chosen - PAGE),
    Enter: () => launch(event.ctrlKey),
    Escape: () => call('quick_close'),
    Tab: () => {},
  };
  if (!steps[event.key] || event.isComposing) return;
  event.preventDefault();
  steps[event.key]();
}

function summon() {
  input.value = '';
  answered = null;
  setVisible(true);
  find();
  input.focus();
}

function take(shown) {
  state.shown = shown;
  state.settings = shown.settings;
  dress();
}

async function start() {
  const [texts, shown] = (await call('quick_boot')) ?? [null, null];
  if (!shown) return;
  setTexts(texts ? JSON.parse(texts) : null);
  [document.documentElement.lang, document.documentElement.dir] = texts ? ['ar', 'rtl'] : ['en', 'ltr'];
  take(shown);
  input.placeholder = T('Open an app');
  input.setAttribute('aria-label', T('Open an app'));
  list.setAttribute('aria-label', T('Results'));
  const key = (words, ...names) => h('span.hint', {}, words, names.map((name) => h('kbd', { dir: 'ltr' }, name)));
  document.body.append(
    h('div.ask', {}, light(h('canvas.flame')), input, glyph('\uE721')),
    list,
    h('footer', {}, caption, h('span.space'), key(T('Open'), 'Enter'), key(T('As admin'), 'Ctrl', 'Enter'), key(T('Close'), 'Esc')));
  input.addEventListener('input', later);
  addEventListener('keydown', keys);
  addEventListener('contextmenu', (event) => event.preventDefault());
  addEventListener('blur', () => setVisible(false));
  addEventListener('focus', () => setVisible(true));
  hear();
  on('summon', summon);
  on('library', later);
  on('settings', async () => take((await call('quick_boot'))[1]));
  await find();
  requestAnimationFrame(() => requestAnimationFrame(() => call('quick_ready')));
  input.focus();
}

start();
