// The list on the side: pages, collections and categories.

import { editCategory, editCollection, groupEntries } from './apps.js';
import { call } from './bridge.js';
import { readable } from './colors.js';
import { open, tick } from './dialogs.js';
import { glyph, h, keyed, put, say } from './dom.js';
import { walk } from './keys.js';
import { showAt } from './menu.js';
import { change, navigate, partOf, ROWS, setQuery, shows, state, watch } from './state.js';
import { T } from './text.js';
import { updateHint } from './update.js';

function makeRow() {
  const sign = glyph('');
  const name = h('span.words', { dir: 'auto' });
  const count = h('span.number');
  const row = h('button.row', { tabIndex: -1 }, sign, name, count);
  row.parts = { sign, name, count };
  return row;
}

/** What happens to apps that are dropped on a row. */
function dropOn(page) {
  const [kind, id] = page.split(':');
  if (kind === 'collection') return (ids) => call('set_in_collection', { id, ids, on: true, says: true });
  if (kind === 'category') return (ids) => call('set_category', { ids, category: id, says: true });
  if (page === 'favorites') return (ids) => call('set_favorite', { ids, on: true }).then(() => call('say_favorites', { ids }));
  if (page === 'hidden') return (ids) => call('set_hidden', { ids, hidden: true });
  return null;
}

function rowMenu(event, page, name) {
  const canHide = !['home', 'all', 'hidden'].includes(page);
  showAt(event, [
    ...groupEntries(page),
    canHide && { text: T('Hide from the sidebar'), sign: '\uED1A', run: () => call('hide_part', { part: partOf(page), name }) },
    { text: T('Choose what to show…'), sign: '\uE71D', run: chooseParts },
  ]);
}

export function createSidebar() {
  const pages = h('div.group');
  const collections = h('div.group');
  const categories = h('div.group');
  const section = (words, add, work, list) => {
    const button = h('button.quiet.icon.small', { title: add, 'aria-label': add, onclick: work }, glyph('\uE710'));
    return h('section', {}, h('div.section', {}, h('h2', {}, words), button), list);
  };
  const collectionPart = section(T('Collections'), T('New collection'), () => editCollection(null), collections);
  const categoryPart = section(T('Categories'), T('New category'), () => editCategory(null), categories);
  const scroller = h('div.scroller', {}, pages, collectionPart, categoryPart);
  const settings = makeRow();
  settings.tabIndex = 0;
  const ring = h('span.ring', { 'aria-hidden': 'true' });
  const status = h('span', { role: 'status', dir: 'auto' });
  const element = h('nav.sidebar', { 'aria-label': T('Sidebar') },
    scroller, h('div.foot', {}, updateHint(), settings, h('div.status-line', {}, ring, status)));
  walk(scroller, '.row');

  function fill(row, one) {
    const { page, name, sign, count, color } = one;
    const { parts } = row;
    say(parts.sign, sign);
    say(parts.name, name);
    say(parts.count, count > 0 ? String(count) : '');
    parts.sign.style.color = color ? readable(color, isDark() ? 0.018 : 0.7, isDark()) : '';
    row.title = name;
    row.setAttribute('aria-label', count > 0 ? `${name}, ${count}` : name);
    const isHere = state.page === page;
    row.classList.toggle('here', isHere);
    row.toggleAttribute('aria-current', isHere);
    if (isHere) row.setAttribute('aria-current', 'page');
    row.onclick = () => {
      setQuery('');
      navigate(page);
    };
    row.oncontextmenu = (event) => (page === 'settings' ? event.preventDefault() : rowMenu(event, page, name));
    const take = dropOn(page);
    row.drop = take && { take };
  }

  function draw() {
    const { library } = state;
    const isHere = (page) => state.page === page;
    const size = (page) => library.pages[page]?.length ?? 0;
    const counted = ['all', 'favorites', 'new', 'hidden'];
    const rows = ROWS.filter(([page]) => (page === 'hidden' ? size(page) > 0 || isHere(page) : shows(partOf(page))))
      .map(([page, name, sign]) => ({ page, name: T(name), sign, count: counted.includes(page) ? size(page) : 0 }));
    const draws = (list, items) => keyed(list, items, (one) => one.page, makeRow, fill);
    draws(pages, rows);
    const groups = (kind, all) => all.map((one) => ({ page: `${kind}:${one.id}`, name: one.name, sign: one.glyph, count: one.count, color: one.color }))
      .filter((one) => shows(one.page));
    collectionPart.hidden = !shows('section:collections');
    categoryPart.hidden = !shows('section:categories');
    draws(collections, groups('collection', library.collections));
    draws(categories, groups('category', library.categories));
    fill(settings, { page: 'settings', name: T('Settings'), sign: '\uE713', count: 0 });
    if (!scroller.querySelector('.row[tabindex="0"]')) (scroller.querySelector('.here') ?? scroller.querySelector('.row'))?.setAttribute('tabindex', '0');
    ring.hidden = !library.isScanning;
    say(status, library.status);
    status.parentElement.title = library.status;
  }

  for (const topic of ['library', 'settings', 'page', 'theme']) watch(topic, draw);
  draw();
  return element;
}

export const isDark = () => document.documentElement.dataset.theme !== 'light';

// ---- What is shown -----------------------------------------------------------------------------

export async function chooseParts() {
  const boxes = [];
  const box = (name, sign, part, isInside) => {
    const one = tick('', { checked: shows(part), 'aria-label': name, onchange: (event) => call('set_part', { part, visible: event.target.checked }) });
    put(one.lastElementChild, glyph(sign), h('span', { dir: 'auto' }, name));
    one.classList.toggle('inside', !!isInside);
    boxes.push(one.box);
    return one;
  };
  const part = (words, ...more) => h('section', {}, h('h3', {}, words), ...more);
  const { collections, categories } = state.library;
  const list = h('div.ticks.tall', {},
    part(T('Sidebar'), ROWS.filter(([page]) => !['home', 'all', 'hidden'].includes(page)).map(([page, name, sign]) => box(T(name), sign, partOf(page)))),
    part(T('Collections'), box(T('The whole section'), '\uE8B7', 'section:collections'),
      collections.map((one) => box(one.name, one.glyph, `collection:${one.id}`, true))),
    part(T('Categories'), box(T('The whole section'), '\uE8FD', 'section:categories'),
      categories.map((one) => box(one.name, one.glyph, `category:${one.id}`, true))),
    part(T('Home page'),
      box(T('Favorites'), '\uE734', 'home:favorites'), box(T('Recent'), '\uE81C', 'home:recent'), box(T('Most used'), '\uE9D9', 'home:frequent'),
      box(T('Collections'), '\uE8B7', 'home:collections'), box(T('Applications'), '\uE71D', 'home:apps')));
  open({
    title: T('Choose what to show'),
    width: 420,
    body: [h('p.quiet-text', {}, T('What is hidden here stays installed. You still find it under All apps and with the search.')), list],
    cancel: T('Done'),
    isSafe: true,
    other: T('Show everything'),
    onOther: () => {
      change({ hiddenParts: [] });
      boxes.forEach((one) => (one.checked = true));
      return false;
    },
  });
}
