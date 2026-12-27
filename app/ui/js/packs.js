// Packs: sets of apps that are installed in one go.

import { call } from './bridge.js';
import { field, isDialogOpen, notice, open, question, textbox } from './dialogs.js';
import { calmly, glyph, h, keyed, put, say, wait } from './dom.js';
import { installQuestion, itemIcon } from './items.js';
import { emptyPage } from './library.js';
import { colorChoice, glyphChoice } from './look.js';
import { showAt, show as showMenu } from './menu.js';
import { navigate, setQuery, state, watch } from './state.js';
import { N, T } from './text.js';

const MOST_APPS = 200;
const MOST_OFFERS = 8;
const TYPING = 350;
const FIRST_COLOR = '#9A7BF5';
const FIRST_GLYPH = '\uE7B8';

export function createPacks() {
  const intro = h('p.intro', {}, T('Sets of apps that set up a PC in one go. Change them as you like, and share them as a file.'));
  const mine = h('div.packs');
  const ready = h('div.packs');
  const none = h('p.quiet-text', {}, T('Put the apps you always want into a pack. On your next PC, or that of a friend, NaRa then installs all of them in one go.'));
  const mineSection = h('section', {}, h('h2', {}, T('My packs')), none, mine);
  const readySection = h('section', {}, h('h2', {}, T('Ready-made')), ready);
  const nothing = h('div');
  const ring = h('span.ring', { hidden: true, role: 'status', 'aria-label': T('One moment') });
  let working = 0;
  // Those whose "Install" was pressed. WinGet can take most of a minute to say what is missing.
  const asking = new Set();
  const element = h('div.page.packs-page', {},
    h('header.head', {}, h('div.names', {}, h('h1', { tabIndex: -1 }, T('Packs')), ring), h('div.tools', {},
      h('button', { onclick: openFile }, T('Open a pack file')), h('button.accent', { onclick: () => edit(null) }, glyph('\uE710'), T('New pack')))),
    intro, mineSection, readySection, nothing);

  function makeCard() {
    const sign = h('span.sign');
    const name = h('h3', { dir: 'auto' });
    const about = h('p.quiet-text', { dir: 'auto' });
    const apps = h('span.stack');
    const caption = h('p.caption', { role: 'status', dir: 'auto' });
    const install = h('button.accent', { onclick: () => installPack(card.pack) }, T('Install'));
    const change = h('button', { onclick: () => edit(card.pack.id, card.pack.isMine) });
    const more = h('button.quiet.icon', { onclick: () => showMenu(entries(card.pack), more) }, glyph('\uE712'));
    const card = h('article.pack', { oncontextmenu: (event) => showAt(event, entries(card.pack)) },
      h('div.top', {}, sign, h('span.two', {}, name, about)), apps, caption, h('div.buttons', {}, install, change, h('span.space'), more));
    card.parts = { sign, name, about, apps, caption, install, change, more };
    return card;
  }

  function fillCard(card, pack) {
    const { parts } = card;
    card.pack = pack;
    card.style.setProperty('--tint', pack.color);
    say(parts.sign, pack.glyph);
    say(parts.name, pack.name);
    say(parts.about, pack.description);
    parts.about.hidden = !pack.description;
    const key = pack.first.map((item) => `${item.id}${item.app}`).join('|');
    if (parts.apps.dataset.shows !== key) {
      parts.apps.dataset.shows = key;
      const rest = pack.count - pack.first.length;
      put(parts.apps, pack.first.map((item) => itemIcon(item, 32)), rest > 0 && h('span.rest', { dir: 'ltr' }, `+${rest}`));
    }
    parts.apps.title = pack.names;
    const isComplete = pack.installed === pack.count;
    const count = N(pack.count, '{0} app', '{0} apps');
    const caption = asking.has(pack.id) ? T('One moment') : pack.isBusy ? T('{0} · {1}', count, T('Installing…'))
      : isComplete ? T('{0} · {1}', count, T('All installed'))
        : pack.installed === null ? count : T('{0} of {1} installed', pack.installed, pack.count);
    say(parts.caption, caption);
    parts.caption.setAttribute('aria-label', T('{0}: {1}', caption, pack.names));
    parts.install.hidden = isComplete || pack.isBusy;
    parts.install.setAttribute('aria-label', T('Install {0}', pack.name));
    const words = pack.isMine ? T('Edit') : T('Make it mine');
    say(parts.change, words);
    parts.change.setAttribute('aria-label', T('{0}, {1}', words, pack.name));
    parts.more.title = T('More');
    parts.more.setAttribute('aria-label', T('More for {0}', pack.name));
  }

  function entries(pack) {
    const { id } = pack;
    return [
      { text: T('Share as a file…'), sign: '\uE72D', run: () => call('pack_share', { id }) },
      pack.hasAppsHere && { text: T('Make a collection of it'), sign: '\uE8B7', run: () => call('pack_collection', { id }) },
      ...(pack.isMine ? [
        { text: T('Duplicate'), sign: '\uE8C8', run: () => call('pack_duplicate', { id }) },
        null,
        {
          text: T('Delete pack…'),
          sign: '\uE74D',
          run: async () => {
            if (await question(T('Delete “{0}”?', pack.name), T('Its apps stay installed. Only the pack goes away.'), T('Delete'))) call('pack_delete', { id });
          },
        },
      ] : []),
    ];
  }

  async function draw() {
    const text = state.query.trim();
    const all = await call('packs', { text });
    if (!all || state.query.trim() !== text) return;
    keyed(mine, all.mine, (pack) => pack.id, makeCard, fillCard);
    keyed(ready, all.ready, (pack) => pack.id, makeCard, fillCard);
    none.hidden = all.mine.length > 0 || !!text;
    mineSection.hidden = !!text && !all.mine.length;
    readySection.hidden = !all.ready.length;
    intro.hidden = !!text;
    put(nothing, text && !all.mine.length && !all.ready.length && emptyPage('\uE721', T('Nothing found for “{0}”', text), T('Try part of the name, or the name of the maker.')));
  }

  async function ask(force) {
    await busy(call('packs_ask', { force }));
    draw();
  }

  async function busy(work) {
    working++;
    ring.hidden = false;
    const answer = await work;
    if (--working === 0) ring.hidden = true;
    return answer;
  }

  async function installPack(pack) {
    if (asking.has(pack.id)) return;
    asking.add(pack.id);
    draw();
    let missing;
    // Another pack, or a change to one, may ask something first. After that the answer can be a different one.
    do {
      while (isDialogOpen()) await wait(250);
      missing = await busy(call('pack_missing', { id: pack.id }));
    } while (isDialogOpen());
    asking.delete(pack.id);
    draw();
    if (!missing) return;
    if (!missing.answered) {
      notice({
        kind: 'error',
        text: T("The list of apps can't be reached. Check your internet connection, then try again."),
        action: { text: T('Get apps'), run: () => navigate('store') },
      });
      return;
    }
    const extra = missing.store.length > 0 && h('div.lines', {}, missing.store.map((item) => h('div.line-row', {},
      itemIcon(item, 24), h('span.name', { dir: 'auto' }, T('{0} is only in the Microsoft Store. Install it there.', item.name)),
      h('button', { 'aria-label': T('{0}, {1}', T('Open the Store'), item.name), onclick: () => call('store_page_open', { id: item.id }) }, T('Open the Store')))));
    if (missing.direct.length) await installQuestion(missing.direct, { extra, collect: pack.id });
    else if (extra) await open({ title: pack.name, width: 480, body: extra, cancel: T('Done'), isSafe: true })?.done;
    draw();
  }

  async function edit(id, isMine) {
    const pack = id ? await call('pack', { id }) : { id: '', name: '', description: '', glyph: FIRST_GLYPH, color: FIRST_COLOR, apps: [] };
    if (!pack) return;
    if (!isMine) pack.id = '';
    const saved = await editPack(pack, id ? T('Edit pack') : T('New pack'));
    if (!saved) return;
    // The search would hide it.
    setQuery('');
    await draw();
    [...mine.children].find((card) => card.dataset.key === saved)?.querySelector('.buttons button:not([hidden])')?.focus();
  }

  async function openFile() {
    const path = await call('pack_pick');
    if (path) openPack(path);
  }

  watch('packs', () => state.page === 'packs' && draw());
  const later = calmly(() => state.page === 'packs' && draw(), 400);
  watch('job', later);

  return {
    element,
    show: () => {
      draw();
      ask(false);
    },
    refresh: later,
    query: calmly(draw, 60),
    focus: () => element.querySelector('h1').focus({ preventScroll: true }),
    hint: () => T('Look for a pack or an app in it'),
  };
}

function appRow(app, sign, words, work) {
  const button = h('button.quiet.icon', { title: words, 'aria-label': words, onclick: () => work(row) }, glyph(sign));
  const row = h('div.line-row', {}, itemIcon(app, 28), h('span.name', { dir: 'auto' }, app.name), button);
  row.app = app;
  return row;
}

const isSame = (a, b) => a.id.toLowerCase() === b.id.toLowerCase();

/** Resolves to the id of the saved pack, or nothing. */
async function editPack(pack, title) {
  const name = textbox({ value: pack.name, maxLength: 60, placeholder: T('Work, Streaming, School…') });
  const about = textbox({ value: pack.description, maxLength: 160 });
  const color = colorChoice(pack.color);
  const sign = glyphChoice(pack.glyph);
  const search = textbox({ placeholder: T('Search for an app by its name') });
  const offers = h('div.lines.offers');
  const message = h('p.quiet-text', { role: 'status' });
  const all = h('button', { hidden: true });
  const count = h('h3', { role: 'status' });
  const chosen = h('div.lines');
  let asked = 0;

  const apps = () => [...chosen.children].map((row) => row.app);
  const has = (app) => apps().some((other) => isSame(other, app));
  const isFull = () => chosen.childElementCount >= MOST_APPS;
  const update = () => {
    say(count, T('{0}: {1}', T('Apps in this pack'), chosen.childElementCount));
    dialog?.setOff(!name.value.trim() || !chosen.childElementCount);
  };
  /** The keyboard goes on with the next one. */
  const takeOut = (row) => {
    const next = row.nextElementSibling ?? row.previousElementSibling;
    row.remove();
    (next?.querySelector('button') ?? search).focus();
    update();
  };
  const add = (app) => {
    if (has(app)) return true;
    if (isFull()) {
      say(message, T('A pack has room for {0} apps.', MOST_APPS));
      return false;
    }
    chosen.append(appRow(app, '\uE711', T('Remove {0}', app.name), takeOut));
    update();
    return true;
  };
  const offer = (found, most) => {
    const left = found.filter((app) => !has(app)).slice(0, most);
    put(offers, left.map((app) => appRow(app, '\uE710', T('Add {0}', app.name), (row) => add(app) && takeOut(row))));
    return left.length;
  };
  const addAll = () => {
    all.hidden = offers.childElementCount < 2;
    say(all, N(offers.childElementCount, 'Add all {0} apps', 'Add all {0} apps'));
  };
  all.addEventListener('click', () => {
    for (const row of [...offers.children]) {
      if (!add(row.app)) break;
      row.remove();
    }
    addAll();
    search.focus();
  });

  const look = async (work, most, isEmpty) => {
    const mine = ++asked;
    put(message, h('span.ring', { 'aria-hidden': 'true' }), T('One moment'));
    const found = await work((known) => mine === asked && offer(known, most));
    if (mine !== asked) return;
    say(message, '');
    const isThere = found && offer(found, most);
    if (!found) say(message, T("The list of apps can't be reached. Check your internet connection, then try again."));
    else if (!isThere) say(message, isEmpty);
    addAll();
  };
  const find = calmly(() => {
    const text = search.value.trim();
    if ([...text].length < 2) return;
    look(async (early) => {
      const known = (await call('store_on_shelf', { text })) ?? [];
      early(known);
      const found = await call('store_search', { text });
      if (!found) return known.length ? known : null;
      return [...known, ...found.filter((app) => !known.some((other) => isSame(other, app)))];
    }, MOST_OFFERS, T('Nothing found for “{0}”', text));
  }, TYPING);
  search.addEventListener('input', () => {
    asked++;
    all.hidden = true;
    say(message, '');
    offers.replaceChildren();
    find();
  });
  search.addEventListener('keydown', (event) => {
    if (event.key !== 'Enter') return;
    event.preventDefault();
    offers.querySelector('button')?.focus();
  });
  const fromHere = h('button', {
    onclick: () => {
      find.stop();
      search.value = '';
      look(async (early) => {
        const known = (await call('shelf_installed')) ?? [];
        early(known);
        const found = await call('store_installed');
        return found ? [...known, ...found.filter((app) => !known.some((other) => isSame(other, app)))] : known;
      }, MOST_APPS, T('There is nothing more to add from this PC.'));
    },
  }, T('Add apps from this PC'));

  pack.apps.forEach((app) => chosen.append(appRow(app, '\uE711', T('Remove {0}', app.name), takeOut)));
  name.addEventListener('input', update);
  let saved = null;
  const dialog = open({
    title,
    width: 520,
    confirm: T('Save'),
    cancel: T('Cancel'),
    focus: name,
    isOff: !pack.name.trim() || !pack.apps.length,
    body: [
      field(T('Name'), name), field(T('Short description (optional)'), about), color, sign,
      field(T('Add apps'), search), message, offers, h('div.buttons', {}, all, fromHere), count, chosen,
    ],
    onConfirm: async () => {
      const draft = { ...pack, name: name.value.trim(), description: about.value.trim(), color: color.value, glyph: sign.value, apps: apps().map(({ id, name: of }) => ({ id, name: of })) };
      saved = await call('pack_save', { draft });
    },
  });
  update();
  await dialog?.done;
  asked++;
  return saved;
}

/** Somebody else's pack: shows what is in it before it is kept. */
export async function openPack(path) {
  const pack = await call('pack_read', { path });
  if (!pack) return;
  // Those that NaRa does not know come first: they are the ones to look at.
  const unknown = pack.apps.filter((app) => !app.color);
  const known = pack.apps.filter((app) => app.color);
  const list = (apps) => h('div.lines', {}, apps.map((app) => h('div.line-row', {}, itemIcon(app, 24),
    h('span.name', { dir: 'auto' }, app.name), !app.color && h('span.quiet-text', { dir: 'ltr' }, app.id))));
  const dialog = open({
    title: pack.name,
    width: 480,
    confirm: T('Keep it'),
    cancel: T('Cancel'),
    body: [
      pack.description && h('p', { dir: 'auto' }, pack.description),
      unknown.length > 0 && h('p.warning', {}, glyph('\uE7BA'), h('span', {}, N(unknown.length,
        'NaRa does not know {0} app in it. Make sure it is the one you expect: anybody can use a similar name.',
        'NaRa does not know {0} apps in it. Make sure they are the ones you expect: anybody can use a similar name.'))),
      h('div.pack-apps', { tabIndex: 0 }, unknown.length > 0 && list(unknown), known.length > 0 && list(known)),
      h('p.quiet-text', {}, T('It goes to your packs. Nothing is installed until you choose Install there.')),
    ],
  });
  if (!dialog) {
    notice({ kind: 'info', text: T('NaRa is still waiting for an answer. Open the pack again after that.') });
    return;
  }
  if (!(await dialog.done)) return;
  await call('pack_save', { draft: { ...pack, id: '' } });
  setQuery('');
  navigate('packs');
  notice({ kind: 'success', text: T('{0} was added.', pack.name) });
}

