// The PC diary: which apps came, changed or went, day by day.

import { appEntries } from './apps.js';
import { call } from './bridge.js';
import { question } from './dialogs.js';
import { calmly, glyph, h, put, say } from './dom.js';
import { itemIcon } from './items.js';
import { appIcon } from './icons.js';
import { emptyPage } from './library.js';
import { show as showMenu, showAt } from './menu.js';
import { app, navigate, state, watch } from './state.js';
import { T } from './text.js';

const SPANS = [['any', 'Any time'], ['today', 'Today'], ['threeDays', '3 days'], ['week', 'A week'], ['month', 'A month']];
const TOPICS = [['all', 'All'], ['added', 'Added'], ['updated', 'Updated'], ['removed', 'Removed'], ['startup', 'Startup']];

export function createDiary() {
  let [span, topic] = ['any', 'all'];
  let isOpen = false;
  /** Only the answer to the last question counts. */
  let asked = 0;

  /** A row of which one is chosen. */
  function pills(label, all, value, work) {
    const name = `pills-${label}`;
    return h('fieldset.pills', {}, h('legend', {}, label), h('div', {}, all.map(([key, words]) => h('label', {},
      h('input', { type: 'radio', name, checked: key === value, onchange: () => work(key) }), h('span', {}, T(words))))));
  }

  const more = h('button.quiet.icon', { title: T('More'), 'aria-label': T('More') }, glyph('\uE712'));
  more.addEventListener('click', () => showMenu([{
    text: T('Clear the diary…'),
    sign: '\uE74D',
    run: async () => {
      if (await question(T('Clear the diary?'), T('The list starts empty again. Your apps stay as they are.'), T('Clear'))) call('diary_clear');
    },
  }], more));
  const since = h('p.quiet-text', { dir: 'auto' });
  const count = h('span.count', { role: 'status' });
  const days = h('div.days');
  const element = h('div.page.diary', {},
    h('header.head', {}, h('div.names', {}, h('h1', { tabIndex: -1 }, T('PC diary')), count), h('div.tools', {}, more)),
    h('p.intro', {}, T('Which apps came, changed or went on this PC, day by day.')),
    h('div.filters', {},
      pills(T('Since when is something wrong?'), SPANS, span, (value) => ((span = value), draw())),
      pills(T('What to show'), TOPICS, topic, (value) => ((topic = value), draw()))),
    days, since);

  function makeRow(row) {
    const known = row.app && app(row.app);
    const menu = async (event) => {
      const { button, clientX, clientY, target } = event;
      event.preventDefault();
      showAt({ button, clientX, clientY, target, preventDefault() {}, stopPropagation() {} }, await appEntries([row.app]));
    };
    const body = [
      h(`span.event.${row.kind}`, {}, glyph(row.glyph)),
      known ? appIcon(known, 32) : itemIcon({ name: row.name }, 32),
      h('span.two', {}, h('span.name', { dir: 'auto' }, row.name), h('span.about', { dir: 'auto' }, row.what)),
      h('span.used', { dir: 'auto' }, row.time),
    ];
    if (known) return h('button.line', { onclick: menu, oncontextmenu: menu }, body);
    return h('div.line', {}, body, row.again && h('button', {
      'aria-label': T('Get {0} again', row.name), onclick: () => navigate('store', { query: row.again }),
    }, T('Get it again')));
  }

  async function draw() {
    if (!isOpen) return;
    const text = state.query;
    const number = ++asked;
    const page = await call('diary', { topicName: topic, spanName: span, text });
    if (!page || !isOpen || number !== asked) return;
    say(count, page.count);
    count.hidden = !page.days.length;
    say(since, page.since);
    more.hidden = !page.hasEntries;
    put(days, page.days.map((day) => h('section', {}, h('h2', { dir: 'auto' }, day.name), h('div.panel', {}, day.rows.map(makeRow)))),
      !page.days.length && emptyPage('\uE787', page.emptyTitle, page.emptyText));
  }

  const later = calmly(draw, 120);
  watch('diary', later);
  return {
    element,
    show: () => {
      isOpen = true;
      draw();
    },
    hide: () => {
      isOpen = false;
      days.replaceChildren();
    },
    refresh: later,
    query: later,
    focus: () => element.querySelector('h1').focus({ preventScroll: true }),
    hint: () => T('Look for an app in the diary'),
  };
}
