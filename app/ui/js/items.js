// Apps that can be installed: how one is drawn, and the question before anything is downloaded.

import { launch } from './apps.js';
import { call } from './bridge.js';
import { open, tick, waiting } from './dialogs.js';
import { glyph, h, say } from './dom.js';
import { picture, repicture, sourceOf } from './icons.js';
import { state, watch } from './state.js';
import { N, T } from './text.js';

/** Of what is on the shelf NaRa has the picture. Of anything else there is one as soon as the app is on this PC. */
export function itemSource(item) {
  if (item.color) return `apps/${encodeURIComponent(item.id)}.png`;
  const app = item.app && state.apps.get(item.app);
  return app ? sourceOf(app) : null;
}

export const itemIcon = (item, side) => picture(item.name, itemSource(item), side, item.color);

/** Every card of an item that is on the page hears of its news. */
const cards = new Map();

watch('job', (item) => {
  const key = item.id.toLowerCase();
  for (const card of cards.get(key) ?? []) if (card.isConnected) fillItem(card, { ...card.item, ...item }, card.isReady);
});

function statusOf(item) {
  switch (item.state) {
    case 'waiting': return T('Waiting');
    case 'downloading': return item.percent === null ? T('Downloading…') : T('Downloading {0}%', item.percent);
    case 'installing': return T('Installing…');
    case 'failed': return T("Didn't work. {0}", item.error);
    default: return '';
  }
}

/** `onTick(item, isTicked)` puts a tick in front, for several at once. */
export function makeItem({ install, onTick }) {
  const box = h('input', { type: 'checkbox', onchange: () => onTick(card.item, box.checked) });
  const icon = h('span.lift');
  const name = h('span.name', { dir: 'auto' });
  const about = h('span.about', { dir: 'auto' });
  const status = h('span.about.status', { role: 'status', dir: 'auto' });
  const bar = h('progress', { max: 100, 'aria-hidden': 'true' });
  const done = h('span.done', {}, glyph('\uE73E'), h('span', {}, T('Installed')));
  const action = h('button');
  const cancel = h('button.quiet.icon', { onclick: () => call('store_cancel', { id: card.item.id }) }, glyph('\uE711'));
  const card = h('article.item', {}, icon, h('span.two', {}, name, about, status, bar), done, action, cancel, onTick && h('label.corner', {}, box));
  card.parts = { box, icon, name, about, status, bar, done, action, cancel };
  action.addEventListener('click', () => {
    const { item } = card;
    if (item.state === 'installed') launch(item.app);
    else if (item.isStoreOnly) call('store_page_open', { id: item.id });
    else install([item]);
  });
  return card;
}

/** `isReady`: the connection is there, so something can be installed. */
export function fillItem(card, item, isReady) {
  const { parts } = card;
  card.isReady = isReady;
  const key = item.id.toLowerCase();
  if (!cards.has(key)) cards.set(key, new Set());
  cards.get(key).add(card);
  card.item = item;
  if (parts.icon.firstChild) repicture(parts.icon.firstChild, item.name, itemSource(item), item.color);
  else parts.icon.append(itemIcon(item, 40));
  say(parts.name, item.name);
  say(parts.about, item.text || (item.color ? '' : item.id));
  const isActive = ['waiting', 'downloading', 'installing'].includes(item.state);
  const status = statusOf(item);
  parts.about.hidden = !!status;
  parts.status.hidden = !status;
  say(parts.status, status);
  parts.bar.hidden = !isActive;
  if (item.state === 'downloading' && item.percent !== null) parts.bar.value = item.percent;
  else parts.bar.removeAttribute('value');
  const isInstalled = item.state === 'installed';
  parts.done.hidden = !isInstalled || !!item.app;
  parts.action.hidden = isActive || (isInstalled && !item.app);
  const words = isInstalled ? T('Open') : item.state === 'failed' ? T('Try again') : item.isStoreOnly ? T('Open the Store') : T('Install');
  say(parts.action, words);
  parts.action.className = isInstalled || item.isStoreOnly ? '' : 'soft';
  parts.action.setAttribute('aria-label', item.state === 'available' && !item.isStoreOnly ? T('Install {0}', item.name) : T('{0}, {1}', words, item.name));
  parts.action.disabled = !isReady && !isInstalled && !item.isStoreOnly;
  parts.cancel.hidden = !['waiting', 'downloading'].includes(item.state);
  parts.cancel.title = T('Cancel');
  parts.cancel.setAttribute('aria-label', T('{0}, {1}', T('Cancel'), item.name));
  parts.box.hidden = !canTick(item);
  parts.box.disabled = !isReady;
  parts.box.setAttribute('aria-label', T('Choose {0}', item.name));
  card.dataset.state = item.state;
}

/** Cards that are gone are not to be kept for their news. */
export function forgetCards() {
  for (const [key, set] of cards) {
    for (const card of set) if (!card.isConnected) set.delete(card);
    if (!set.size) cards.delete(key);
  }
}

export const canTick = (item) => ['available', 'failed'].includes(item.state) && !item.isStoreOnly;

const link = (words, address, name) =>
  address && h('button.link', { 'aria-label': T('{0}, {1}', words, name), title: address, onclick: () => call('open_link', { address }) }, words);

function described(app) {
  return h('article.about-app', {},
    h('h3', { dir: 'auto' }, app.name),
    h('p.quiet-text', { dir: 'auto' }, app.line),
    !app.isKnown && h('p.warning', {}, glyph('\uE7BA'), h('span', {},
      T('Not one of the apps NaRa recommends. Make sure this is the maker you expect: anybody can use a similar name.'))),
    app.needsAdmin && h('p.quiet-text', {}, T('Windows will ask for permission.')),
    h('div.links', {}, link(T('Website'), app.website, app.name),
      app.licenseUrl ? link(app.license, app.licenseUrl, app.name) : app.hasLicense && h('span.quiet-text', { dir: 'auto' }, app.license)),
    app.terms.map((one) => h('section', {}, h('h4', { dir: 'auto' }, one.title),
      one.text && h('div.notes', { dir: 'auto', tabIndex: 0 }, one.text), link(T('Read the terms'), one.url, app.name))));
}

/**
 * Shows who makes these apps and what they ask for, and installs them after a yes. `extra` goes below the list, and `collect` is a pack
 * that may become a collection. Resolves to whether something is being installed.
 */
export async function installQuestion(items, { extra, collect } = {}) {
  const titleOf = (names) => (names.length === 1 ? T('Install {0}?', names[0]) : N(names.length, 'Install {0} app?', 'Install {0} apps?'));
  let ready = [];
  const gather = collect && tick(T('Also make a collection of it'), { checked: true });
  const dialog = open({
    title: titleOf(items.map((item) => item.name)),
    width: 500,
    confirm: T('Install'),
    cancel: T('Cancel'),
    isOff: true,
    body: waiting(T('Getting the details…')),
  });
  if (!dialog) return false;
  call('store_details', { ids: items.map((item) => item.id) }).then((details) => {
    if (dialog.isOver) return;
    ready = details?.ready ?? [];
    dialog.set({
      title: ready.length ? titleOf(ready.map((app) => app.name)) : dialog.options.title,
      isOff: !ready.length,
      body: [
        h('div.about-apps', { tabIndex: 0, role: 'group', 'aria-label': T('Details') }, ready.map(described)),
        (details?.notes ?? []).map((note) => h('p.quiet-text', { dir: 'auto' }, note)),
        extra,
        ready.length > 0 && gather,
        ready.length > 0 && h('p.quiet-text', {}, ready.length === 1
          ? T('By installing this app you accept the license terms of its maker.')
          : T('By installing these apps you accept the license terms of their makers.')),
      ],
    });
  });
  if (!(await dialog.done) || !ready.length) return false;
  await call('store_install', { ids: ready.map((app) => app.id), collect: gather?.box.checked ? collect : null });
  return true;
}

