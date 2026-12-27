// "Get apps": a shelf of apps that many want, and a search for all the others.

import { call } from './bridge.js';
import { calmly, glyph, h, keyed, put, say } from './dom.js';
import { canTick, fillItem, forgetCards, installQuestion, makeItem } from './items.js';
import { emptyPage } from './library.js';
import { state, watch } from './state.js';
import { N, T } from './text.js';

const SHORTEST = 2;
const TYPING = 350;
const SLOW = 6_000;

const TROUBLE = {
  Missing: ['This PC needs one more part from Microsoft', 'It is called Windows Package Manager and downloads the apps. Windows normally sets it up by itself shortly after the first sign-in. You can wait for that, or set it up now.', 'Set it up'],
  Outdated: ['A part of Windows is too old', 'The Windows Package Manager, which downloads the apps, needs an update. In the Microsoft Store it is called App Installer. Update it there, then try again.', 'Open the Store'],
  Blocked: ['Getting apps is switched off on this PC', 'An administrator has switched off the Windows Package Manager, which downloads the apps.', null],
  Offline: ['No connection', "The list of apps can't be reached. Check your internet connection, then try again.", null],
};

export function createStore() {
  const ticked = new Map();
  let shelf = null;
  let results = null;
  let searched = '';
  /** What WinGet is looking for right now. */
  let asking = '';
  let working = 0;

  const slow = h('p.quiet-text', { role: 'status', hidden: true }, T('Windows is getting the list of apps. The first time this can take a minute or two.'));
  const ring = h('span.ring', { hidden: true, role: 'status', 'aria-label': T('One moment') });
  const trouble = h('div.trouble');
  const lists = h('div.sections');
  const nothing = h('div');
  const chosen = h('button.accent', { onclick: () => install([...ticked.values()]) });
  const bar = h('div.bar', { hidden: true }, chosen, h('button', { onclick: clear }, T('Clear')));
  const element = h('div.page.store', {},
    h('header.head', {}, h('div.names', {}, h('h1', { tabIndex: -1 }, T('Get apps')), ring)),
    h('p.intro', {}, T("Downloaded from the makers' own servers with the Windows Package Manager.")),
    slow, trouble, lists, nothing);

  async function install(items) {
    if (await installQuestion(items)) clear();
  }

  function clear() {
    ticked.clear();
    lists.querySelectorAll('.corner input').forEach((box) => (box.checked = false));
    drawBar();
  }

  function onTick(item, isTicked) {
    if (isTicked) ticked.set(item.id, item);
    else ticked.delete(item.id);
    drawBar();
  }

  const isReady = () => shelf?.state === 'Ready';

  function drawBar() {
    const hadFocus = bar.contains(document.activeElement);
    bar.hidden = !ticked.size;
    say(chosen, N(ticked.size, 'Install {0} app', 'Install {0} apps'));
    chosen.disabled = !isReady();
    if (bar.hidden && hadFocus) focus();
  }

  /** Something that may take long because of the network. */
  async function busy(work) {
    working++;
    ring.hidden = false;
    const hint = setTimeout(() => (slow.hidden = false), SLOW);
    try {
      return await work();
    } finally {
      clearTimeout(hint);
      if (--working === 0) ring.hidden = slow.hidden = true;
    }
  }

  function draw() {
    const text = state.query.trim();
    const isSearch = [...text].length >= SHORTEST;
    const sections = isSearch && results ? [{ name: T('Search results'), items: results }] : shelf?.sections ?? [];
    keyed(lists, sections, (one) => one.name, () => {
      const list = h('div.items');
      const section = h('section', {}, h('h2'), list);
      section.list = list;
      return section;
    }, (section, one) => {
      say(section.firstElementChild, one.name);
      keyed(section.list, one.items, (item) => item.id, () => makeItem({ install, onTick }), (card, item) => {
        fillItem(card, item, isReady());
        const { box } = card.parts;
        box.checked = ticked.has(item.id) && canTick(item);
      });
    });
    for (const [id, item] of ticked) if (!canTick(item)) ticked.delete(id);
    forgetCards();
    drawBar();
    put(nothing, isSearch && results && !results.length && searched === text
      && emptyPage('\uE721', T('Nothing found for “{0}”', text), T('Try part of the name, or the name of the maker.')));
    drawTrouble();
  }

  function drawTrouble() {
    const words = TROUBLE[shelf?.state];
    const key = words ? shelf.state : '';
    if (trouble.dataset.shows === key) return;
    trouble.dataset.shows = key;
    const [title, about, second] = words ?? [];
    put(trouble, words && h('div.panel.message', { role: 'status' }, glyph('\uE7BA', '.big'),
      h('span.two', {}, h('h3', {}, T(title)), h('p', {}, T(about))),
      h('div.buttons', {}, second && h('button.accent', { onclick: () => again('store_set_up') }, T(second)), h('button', { onclick: () => again('store_connect') }, T('Try again')))));
  }

  async function again(command) {
    await busy(() => call(command));
    await look();
    if (state.query.trim()) search();
  }

  async function look() {
    shelf = (await call('store_shelf')) ?? shelf;
    if (results?.length) {
      const now = await call('store_items', { items: results.map(({ id, name }) => [id, name]) });
      now?.forEach(renew);
    }
    draw();
  }

  /** What was found by searching goes on living: it is downloaded, installed or gone. */
  function renew(item) {
    const key = item.id.toLowerCase();
    results = results?.map((one) => (one.id.toLowerCase() === key ? { ...one, ...item } : one)) ?? null;
  }

  const search = calmly(async () => {
    const text = state.query.trim();
    if ([...text].length < SHORTEST) return;
    const known = (await call('store_on_shelf', { text })) ?? [];
    const isStill = () => state.query.trim() === text;
    if (!isStill()) return;
    // What is on the shelf is there at once.
    [results, searched] = [known.length ? known : null, ''];
    draw();
    if (['Missing', 'Outdated', 'Blocked'].includes(shelf?.state)) return;
    asking = text;
    const found = await busy(() => call('store_search', { text }));
    if (asking === text) asking = '';
    if (!isStill()) return;
    const ids = new Set(known.map((item) => item.id.toLowerCase()));
    const rest = (found ?? []).filter((item) => !ids.has(item.id.toLowerCase()));
    // Those that NaRa knows come first: many apps carry the name of a famous one.
    [results, searched] = [[...known, ...rest.filter((item) => item.color), ...rest.filter((item) => !item.color)], found ? text : ''];
    shelf = (await call('store_shelf')) ?? shelf;
    draw();
  }, TYPING);

  function query() {
    const text = state.query.trim();
    if ([...text].length < SHORTEST) {
      search.stop();
      [results, searched] = [null, ''];
      draw();
    } else {
      search();
    }
  }

  async function show() {
    // Another page may have sent the user here to look for something.
    if (searched !== state.query.trim()) {
      [results, searched] = [null, ''];
      query();
    }
    await look();
    if (!shelf?.state || shelf.state === 'Offline') await busy(() => call('store_connect'));
    else if (!shelf.isFresh) await busy(() => call('store_refresh', { more: (results ?? []).map((item) => item.id) }));
    await look();
    // Without a connection there was no answer.
    if (state.page === 'store' && ![searched, asking].includes(state.query.trim())) query();
  }

  /** News of a job: the card has heard of it already. A new one may have to go up to the others. */
  watch('job', (item) => {
    renew(item);
    if (state.page !== 'store') return;
    if (!canTick(item)) ticked.delete(item.id);
    drawBar();
    refreshLater();
  });
  const refreshLater = calmly(() => state.page === 'store' && look(), 400);

  /** Before the page is ready its buttons cannot be pressed, and so cannot have the keyboard. */
  const focus = () => ((isReady() && lists.querySelector('button:not([hidden], :disabled)')) || element.querySelector('h1')).focus({ preventScroll: true });
  return {
    element, bar, show, query, focus,
    refresh: () => refreshLater(),
    hint: () => T('Search for apps to install'),
  };
}
