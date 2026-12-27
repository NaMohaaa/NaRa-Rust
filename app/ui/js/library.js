// Home, all apps, favorites, collections, categories and what the search finds.

import { addApp, appEntries, editApp, groupEntries, launch, tidyDesktop } from './apps.js';
import { call } from './bridge.js';
import { calmly, glyph, h, keyed, put, say } from './dom.js';
import { mayDrag, wasDragged } from './drag.js';
import { light, pcMood, shine } from './fire.js';
import { appIcon, marked, refreshIcon, tint } from './icons.js';
import { keepStop, latin, walk } from './keys.js';
import { show as showMenu, showAt } from './menu.js';
import { appsOf, change, navigate, rowOf, setQuery, shows, state, watch, welcome } from './state.js';
import { N, T } from './text.js';

const ICONS = { Small: 36, Medium: 48, Large: 72 };
const CARD_WIDTH = 210;

const SORTS = [
  ['Name', 'Name'], ['MostUsed', 'Most used'], ['RecentlyUsed', 'Recently used'], ['RecentlyInstalled', 'Recently installed'], ['Custom', 'My order'],
];

/** These have an order of their own. */
const OWN_ORDER = ['favorites', 'recent', 'frequent', 'new'];
const hasOwnOrder = (page) => OWN_ORDER.includes(page) || page.startsWith('collection:');
const canReorder = (page) => ['home', 'all', 'favorites'].includes(page) || page.startsWith('collection:');

const EMPTY = {
  favorites: ['\uE734', 'No favorites yet', 'Right-click any app and choose Add to favorites, or drag it onto Favorites in the sidebar.'],
  recent: ['\uE81C', 'Nothing launched yet', 'Apps you open from NaRa show up here, newest first.'],
  frequent: ['\uE9D9', 'Nothing launched yet', 'Your most used apps collect here as you open them from NaRa.'],
  new: ['\uE710', 'No new apps this week', 'When you install something, NaRa finds it by itself and lists it here.'],
  collection: ['\uE8B7', 'This collection is empty', 'Drag apps onto it in the sidebar, or right-click an app and choose Add to collection.'],
  category: ['\uE8EC', 'Nothing in this category', 'Right-click an app and choose Category to move it here.'],
  hidden: ['\uED1A', 'No hidden apps', 'Apps you hide are kept here.'],
  other: ['\uE71D', 'No apps found', 'Try Rescan now in Settings, or add an app yourself.'],
};

export function emptyPage(sign, title, text, ...more) {
  return h('div.empty', {}, glyph(sign, '.big'), h('h2', { dir: 'auto' }, title), h('p', { dir: 'auto' }, text), ...more);
}

// ---- Tiles and rows ----------------------------------------------------------------------------

const describe = (app) => (app.description ? `${app.name}\n${app.description}` : app.name);

function fillName(element, app, parts) {
  marked(element, app.name, parts);
  element.style.color = app.color ? `var(--name-${app.color.slice(1).toLowerCase()}, ${app.color})` : '';
}

function makeTile(side) {
  const icon = h('span.lift');
  const name = h('span.name', { dir: 'auto' });
  const star = glyph('\uE735', '.star');
  const badge = h('span.badge', {}, T('New'));
  const tile = h('div.tile', { role: 'option', tabIndex: -1 }, icon, name, star, badge);
  tile.parts = { icon, name, star, badge, side };
  return tile;
}

function fillTile(tile, app) {
  const { icon, name, star, badge, side } = tile.parts;
  tile.dataset.id = app.id;
  if (icon.firstChild) refreshIcon(icon.firstChild, app);
  else icon.append(appIcon(app, side));
  fillName(name, app);
  star.hidden = !app.favorite;
  badge.hidden = !app.isNew;
  tile.classList.toggle('faded', app.hidden);
  tile.title = describe(app);
  tile.setAttribute('aria-label', [app.name, app.favorite && T('Favorite'), app.isNew && T('New')].filter(Boolean).join(', '));
}

function makeRow() {
  const icon = h('span.lift');
  const name = h('span.name', { dir: 'auto' });
  const about = h('span.about', { dir: 'auto' });
  const used = h('span.used');
  const star = glyph('\uE735', '.star');
  const row = h('div.line', { role: 'option', tabIndex: -1 }, icon, h('span.two', {}, name, about), star, used);
  row.parts = { icon, name, about, used, star };
  return row;
}

function fillRow(row, app, parts) {
  const { icon, name, about, used, star } = row.parts;
  row.dataset.id = app.id;
  if (icon.firstChild) refreshIcon(icon.firstChild, app);
  else icon.append(appIcon(app, 32));
  fillName(name, app, parts);
  say(about, app.about);
  say(used, app.used ?? '');
  star.hidden = !app.favorite;
  row.classList.toggle('faded', app.hidden);
  row.title = describe(app);
}

function makeCard() {
  const icon = h('span.lift');
  const name = h('span.name', { dir: 'auto' });
  const about = h('span.about');
  const card = h('button.card', { tabIndex: -1 }, icon, h('span.two', {}, name, about));
  card.parts = { icon, name, about };
  return card;
}

function fillCard(card, app, about) {
  const { parts } = card;
  card.dataset.id = app.id;
  if (parts.icon.firstChild) refreshIcon(parts.icon.firstChild, app);
  else parts.icon.append(appIcon(app, 32));
  fillName(parts.name, app);
  say(parts.about, about ?? '');
  card.title = describe(app);
}

/** The colour of a tile is only worked out when somebody points at it. */
function shining(container) {
  const work = ({ target }) => {
    const tile = target.closest?.('[data-id]');
    if (tile && container.contains(tile)) tint(tile, tile);
  };
  container.addEventListener('pointerover', work);
  container.addEventListener('focusin', work);
}

// ---- The page ----------------------------------------------------------------------------------

export function createLibrary() {
  const selected = new Set();
  let anchor = null;
  let results = null;
  let searched = '';
  let cards = 4;

  const title = h('h1', { dir: 'auto', tabIndex: -1 });
  const count = h('span.count', { role: 'status' });
  const sort = h('button.quiet', { onclick: () => showMenu(SORTS.map(([key, words]) => ({ text: T(words), isChosen: state.settings.sort === key, run: () => change({ sort: key }) })), sort) });
  const layout = h('button.quiet.icon', { onclick: () => change({ layout: state.settings.layout === 'List' ? 'Grid' : 'List' }) });
  const add = h('button.quiet.icon', { title: T('Add an app'), 'aria-label': T('Add an app'), onclick: addApp }, glyph('\uE710'));
  const more = h('button.quiet.icon', { title: T('More'), 'aria-label': T('More'), onclick: () => showMenu(groupEntries(state.page), more) }, glyph('\uE712'));
  const head = h('header.head', {}, h('div.names', {}, title, count), h('div.tools', {}, sort, layout, add, more));

  // The hearth: where NaRa lives on Home. The fire burns as hard as the PC works, and its light falls on everything around it.
  const greeting = h('div.greeting');
  const fires = h('canvas.fires');
  const hearth = h('section.hearth', {}, shine(h('span.ember')), fires, greeting);
  light(fires, {
    plate: false,
    fires: [
      { at: 0.10, size: 0.42, ahead: 0.61 }, { at: 0.90, size: 0.46, ahead: 0.23 }, { at: 0.26, size: 0.66, ahead: 0.37 },
      { at: 0.74, size: 0.72, ahead: 0.83 }, { at: 0.50, size: 1, ahead: 0 },
    ],
  });

  const favorites = strip('Favorites', 'favorites');
  const recent = strip('Recent', 'recent');
  const frequent = strip('Most used', 'frequent');
  const shelf = h('div.shelf');
  const collections = h('section.part', {}, h('div.part-head', {}, h('h2', {}, T('Collections'))), shelf);
  const heading = h('h2.apart', {}, T('Applications'));
  const grid = h('div.grid', { role: 'listbox', 'aria-multiselectable': 'true' });
  const nothing = h('div.nothing');
  const element = h('div.page.library', {}, hearth, head, favorites.element, recent.element, frequent.element, collections, heading, grid, nothing);

  function strip(words, page) {
    const list = h('div.cards');
    const all = h('button.quiet', { onclick: () => navigate(page), 'aria-label': `${T(words)}: ${T('See all')}` }, T('See all'));
    walk(list, '.card');
    shining(list);
    list.addEventListener('click', ({ target }) => {
      const card = target.closest('.card');
      if (card && !wasDragged()) launch(card.dataset.id);
    });
    menuOf(list, (id) => [id], page);
    keysOf(list, (id) => [id]);
    list.addEventListener('pointerdown', (event) => {
      const card = event.target.closest('.card');
      if (card) mayDrag(event, { source: card, idsOf: () => [card.dataset.id], scroller: element.parentElement });
    });
    return { element: h('section.part', {}, h('div.part-head', {}, h('h2', {}, T(words)), all), list), list, all };
  }

  function fillStrip(one, apps, isShown, about) {
    one.element.hidden = !isShown || !apps.length;
    if (one.element.hidden) return;
    const first = apps.slice(0, cards);
    one.all.hidden = apps.length <= first.length;
    one.list.style.setProperty('--cards', cards);
    keyed(one.list, first, (app) => app.id, makeCard, (card, app) => fillCard(card, app, about(app)));
    keepStop(one.list, '.card');
  }

  // ---- Choosing ----

  const tiles = () => [...grid.querySelectorAll('[data-id]')];

  function showSelection() {
    for (const tile of tiles()) tile.setAttribute('aria-selected', String(selected.has(tile.dataset.id)));
  }

  function select(ids, isMore = false) {
    if (!isMore) selected.clear();
    ids.forEach((id) => selected.add(id));
    showSelection();
  }

  function pick(tile, event) {
    const { id } = tile.dataset;
    if (event.shiftKey && anchor) {
      const all = tiles().map((one) => one.dataset.id);
      const [from, to] = [all.indexOf(anchor), all.indexOf(id)].sort((a, b) => a - b);
      select(all.slice(Math.max(0, from), to + 1), event.ctrlKey);
      return;
    }
    anchor = id;
    if (event.ctrlKey) {
      if (!selected.delete(id)) selected.add(id);
      showSelection();
    } else {
      select([id]);
    }
  }

  /** Those that something is done with: the whole selection, or the one that was meant if it is not part of it. */
  function meant(id) {
    if (!selected.has(id)) {
      anchor = id;
      select([id]);
    }
    return [...selected];
  }

  const isListed = () => grid.dataset.layout === 'list';

  grid.addEventListener('click', (event) => {
    const tile = event.target.closest('[data-id]');
    if (wasDragged()) return;
    if (!tile) {
      select([]);
      return;
    }
    const isOne = isListed() || state.settings.gridClick !== 'Double';
    if (event.ctrlKey || event.shiftKey || !isOne) pick(tile, event);
    else open(tile);
  });
  grid.addEventListener('dblclick', (event) => {
    const tile = event.target.closest('[data-id]');
    if (tile && !isListed() && state.settings.gridClick === 'Double' && !event.ctrlKey && !event.shiftKey) open(tile);
  });
  grid.addEventListener('pointerdown', (event) => {
    const tile = event.target.closest('[data-id]');
    if (!tile || event.ctrlKey || event.shiftKey) return;
    const page = state.page;
    mayDrag(event, {
      source: tile,
      idsOf: () => (selected.has(tile.dataset.id) ? [...selected] : [tile.dataset.id]),
      list: canReorder(page) && !state.query ? grid : null,
      onOrder: (ids) => call('set_order', { page, ids }),
      scroller: element.parentElement,
    });
  });
  walk(grid, '[data-id]', (tile, event) => {
    if (event.shiftKey) pick(tile, event);
    else if (!event.ctrlKey) select([]);
  });
  shining(grid);
  menuOf(grid, meant);
  keysOf(grid, meant);

  function menuOf(list, idsOf, page) {
    list.addEventListener('contextmenu', async (event) => {
      const tile = event.target.closest('[data-id]');
      if (!tile) return;
      event.preventDefault();
      event.stopPropagation();
      const ids = idsOf(tile.dataset.id);
      const { button, clientX, clientY, target } = event;
      const entries = await appEntries(ids, page ?? state.page);
      showAt({ button, clientX, clientY, target, preventDefault() {}, stopPropagation() {} }, entries);
    });
  }

  function keysOf(list, idsOf) {
    list.addEventListener('keydown', (event) => {
      const tile = event.target.closest('[data-id]');
      if (!tile || event.altKey) return;
      const { id } = tile.dataset;
      if (event.key === 'Enter') launch(id, event.ctrlKey);
      else if (event.key === 'F2') editApp(id);
      else if (event.key === ' ' && list === grid) pick(tile, { ctrlKey: true });
      else if (latin(event) === 'a' && event.ctrlKey && list === grid) select(tiles().map((one) => one.dataset.id));
      else if (event.key === 'Escape' && list === grid && selected.size) select([]);
      else if (event.key === 'Escape' && state.query) clearSearch();
      else return;
      void idsOf;
      event.preventDefault();
      event.stopPropagation();
    });
  }

  function open(tile) {
    select([]);
    launch(tile.dataset.id);
  }

  function clearSearch() {
    setQuery('');
    document.querySelector('.search input')?.focus();
  }

  // ---- Drawing ----

  function draw() {
    const { page, query, library, settings } = state;
    const text = query.trim();
    if (text && results && searched === text) {
      drawResults(text);
      return;
    }
    if (text) return; // the answer is on its way
    results = null;
    const isHome = page === 'home';
    const apps = appsOf(page);
    const row = rowOf(page);
    element.dataset.page = isHome ? 'home' : 'list';
    hearth.hidden = !isHome;
    if (isHome) drawHearth(apps);
    say(title, row?.name ?? '');
    say(count, N(apps.length, '{0} app', '{0} apps'));
    sort.hidden = hasOwnOrder(page);
    say(sort, T('Sort by {0}', T(SORTS.find(([key]) => key === settings.sort)?.[1] ?? 'Name')));
    const isList = settings.layout === 'List' && !isHome;
    layout.hidden = isHome;
    layout.title = isList ? T('Show as grid') : T('Show as list');
    layout.setAttribute('aria-label', layout.title);
    put(layout, glyph(isList ? '\uF0E2' : '\uE8FD'));
    more.hidden = !groupEntries(page).length;

    const byUse = (app) => app.used;
    fillStrip(favorites, isHome ? appsOf('favorites') : [], shows('home:favorites'), (app) => app.about);
    fillStrip(recent, isHome ? appsOf('recent') : [], shows('home:recent'), byUse);
    const most = isHome ? appsOf('frequent') : [];
    fillStrip(frequent, most.length >= 4 ? most : [], shows('home:frequent'), (app) => app.about);
    drawCollections(isHome && shows('home:collections') ? library.collections : []);

    const showsApps = !isHome || shows('home:apps');
    heading.hidden = !isHome || !showsApps || !apps.length;
    // On Home the tools belong to the grid below. Only when it is not there yet: moving it takes the focus away.
    if (isHome && heading.nextElementSibling !== head) heading.after(head);
    else if (!isHome && element.firstElementChild !== head) element.prepend(head);
    title.hidden = isHome;
    count.hidden = isHome;
    head.classList.toggle('beside-heading', isHome);
    head.hidden = isHome && !showsApps;
    fillGrid(showsApps ? apps : [], isList);
    drawNothing(showsApps && !apps.length ? emptyWords(page) : null);
  }

  function emptyWords(page) {
    if (state.library.isScanning && !state.library.apps.length) {
      return ['\uE721', T('Finding your apps'), T('The first scan takes a few seconds. Apps appear here as soon as it is done.')];
    }
    const [sign, words, text] = EMPTY[page.split(':')[0]] ?? EMPTY.other;
    return [sign, T(words), T(text)];
  }

  function drawNothing(words, ...buttons) {
    nothing.hidden = !words;
    const key = words?.join('|') ?? '';
    if (nothing.dataset.shows === key) return;
    nothing.dataset.shows = key;
    put(nothing, words && emptyPage(...words, ...buttons));
  }

  let gridKind = '';

  function fillGrid(apps, isList, parts) {
    const side = ICONS[state.settings.iconScale] ?? ICONS.Medium;
    const kind = isList ? 'list' : `grid-${side}`;
    if (gridKind !== kind) {
      grid.replaceChildren();
      gridKind = kind;
      grid.dataset.layout = isList ? 'list' : 'grid';
      grid.dataset.size = state.settings.iconScale;
    }
    grid.hidden = !apps.length;
    grid.setAttribute('aria-label', title.textContent || T('Applications'));
    keyed(grid, apps, (app) => app.id, () => (isList ? makeRow() : makeTile(side)),
      (tile, app) => (isList ? fillRow(tile, app, parts?.get(app.id)) : fillTile(tile, app)));
    for (const id of selected) if (!apps.some((app) => app.id === id)) selected.delete(id);
    showSelection();
    keepStop(grid, '[data-id]');
  }

  function drawCollections(all) {
    collections.hidden = !all.length;
    keyed(shelf, all, (one) => one.id, () => h('button.collection'), (tile, one) => {
      const page = `collection:${one.id}`;
      const inside = appsOf(page);
      tile.onclick = () => navigate(page);
      tile.oncontextmenu = (event) => showAt(event, groupEntries(page));
      tile.drop = { take: (ids) => call('set_in_collection', { id: one.id, ids, on: true, says: false }) };
      tile.style.setProperty('--tint', one.color);
      const key = [one.name, one.glyph, one.color, one.count, ...inside.slice(0, 4).map((app) => app.icon)].join('|');
      if (tile.dataset.shows === key) return;
      tile.dataset.shows = key;
      put(tile,
        h('span.two', {}, h('span.name', { dir: 'auto' }, glyph(one.glyph), one.name), h('span.about', {}, N(one.count, '{0} app', '{0} apps'))),
        h('span.stack', {}, inside.slice(0, 4).map((app) => appIcon(app, 28))));
    });
  }

  function drawHearth(apps) {
    const { library, isWelcome, settings, shown } = state;
    const key = [isWelcome, apps.length, library.status, settings.startWithWindows, shown.hotkeyError, settings.hotkey, pcMood()].join('|');
    if (greeting.dataset.shows === key) return;
    greeting.dataset.shows = key;
    if (!isWelcome || !apps.length) {
      put(greeting,
        h('h1', { tabIndex: -1 }, pcMood() ?? T('Home')),
        h('p.status', { role: 'status' }, library.status));
      return;
    }
    const how = settings.hotkeyEnabled && !shown.hotkeyError
      ? T('Press {0} anywhere to search and open them.', settings.hotkey)
      : T('To come back here, click the NaRa icon next to the clock. Windows may keep it behind the small arrow there.');
    put(greeting,
      h('h1', { tabIndex: -1 }, N(apps.length, 'NaRa found {0} app on this PC', 'NaRa found {0} apps on this PC')),
      h('p', { dir: 'auto' }, `${how} ${T('New installs show up by themselves. With everything in one place, your desktop shortcuts can go.')}`),
      h('div.buttons', {},
        h('button.accent', { onclick: tidyDesktop }, T('Tidy my desktop')),
        !settings.startWithWindows && h('button', { onclick: () => call('start_with_windows', { on: true }) }, T('Start with Windows')),
        h('button', { onclick: () => welcome(false) }, T('Got it'))));
  }

  // ---- Searching ----

  const search = calmly(async () => {
    const text = state.query.trim();
    if (!text) return;
    const found = await call('search', { text });
    if (!found || state.query.trim() !== text) return;
    const isNew = searched !== text;
    [results, searched] = [found, text];
    drawResults(text, isNew);
  }, 30);

  function drawResults(text, isNew) {
    element.dataset.page = 'results';
    [hearth, favorites.element, recent.element, frequent.element, collections, heading, sort, layout, more].forEach((one) => (one.hidden = true));
    element.prepend(head);
    head.hidden = title.hidden = count.hidden = false;
    head.classList.remove('beside-heading');
    say(title, T('Search results'));
    const parts = new Map(results.map((hit) => [hit.id, hit.parts]));
    const apps = results.map((hit) => state.apps.get(hit.id)).filter(Boolean);
    say(count, N(apps.length, '{0} result', '{0} results'));
    const before = isNew ? null : [...selected][0];
    fillGrid(apps, true, parts);
    // The best one is chosen, so that Enter opens it.
    const first = apps.find((app) => app.id === before) ?? apps[0];
    select(first ? [first.id] : []);
    if (isNew) element.parentElement?.scrollTo(0, 0);
    drawNothing(apps.length ? null : ['\uE721', T('Nothing matches “{0}”', text),
      T("Try part of the name, the maker or a category. Apps that aren't installed the usual way can be added with the + button.")],
    [...text].length >= 2 && h('button.accent', { onclick: () => navigate('store', { query: text }) }, T('Look for “{0}” in Get apps', text)));
  }

  /** For the keys in the search box. */
  function moveChoice(by) {
    const all = tiles();
    if (!all.length) return;
    const at = all.findIndex((tile) => selected.has(tile.dataset.id));
    const tile = all[Math.max(0, Math.min(all.length - 1, at + by))];
    select([tile.dataset.id]);
    tile.scrollIntoView({ block: 'nearest' });
  }

  async function openChoice(asAdmin) {
    const text = state.query.trim();
    if (!text) return;
    if (searched !== text) {
      // Typed faster than the answer came: whatever is on the page belongs to other words.
      search.stop();
      const found = await call('search', { text });
      if (state.query.trim() !== text) return;
      [results, searched] = [found ?? [], text];
      drawResults(text, true);
    }
    const [id] = selected;
    if (id) launch(id, asAdmin);
  }

  function refresh() {
    if (state.query.trim()) search();
    draw();
  }

  const measure = new ResizeObserver(([{ contentRect }]) => {
    const wanted = Math.max(2, Math.floor((contentRect.width + 10) / (CARD_WIDTH + 10)));
    if (wanted === cards) return;
    cards = wanted;
    if (state.page === 'home' && !state.query) draw();
  });
  measure.observe(element);

  watch('load', () => state.page === 'home' && !state.query && drawHearth(appsOf('home')));
  watch('launching', (id) => {
    if (!state.settings.animations) return;
    for (const tile of element.querySelectorAll('[data-id]')) {
      if (tile.dataset.id !== id) continue;
      tile.classList.remove('igniting');
      requestAnimationFrame(() => tile.classList.add('igniting'));
      setTimeout(() => tile.classList.remove('igniting'), 1200);
    }
  });

  return {
    element,
    refresh,
    show() {
      // What was chosen on another page is out of sight, so nothing may happen to it any more.
      select([]);
      anchor = null;
      refresh();
    },
    hide: () => select([]),
    query: refresh,
    moveChoice,
    openChoice,
    focus: () => (grid.querySelector('[tabindex="0"]') ?? title).focus({ preventScroll: true }),
    clearSelection: () => selected.size > 0 && !state.query && (select([]), true),
  };
}


