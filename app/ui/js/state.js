// What the page knows. The Rust side owns all of it; this is only the last it said.

import { call } from './bridge.js';
import { calmly } from './dom.js';
import { T } from './text.js';

const rooms = new Map();

/** Hears of a change of: library, settings, update, page, store, packs, diary, jobs, scan. */
export function watch(topic, work) {
  if (!rooms.has(topic)) rooms.set(topic, new Set());
  rooms.get(topic).add(work);
}

export function tell(topic, news) {
  rooms.get(topic)?.forEach((work) => work(news));
}

export const state = {
  version: '',
  library: { apps: [], pages: {}, collections: [], categories: [], status: '', isScanning: false, removed: 0 },
  /** By id, for everything that only knows an id. */
  apps: new Map(),
  settings: {},
  shown: {},
  update: {},
  page: 'home',
  history: [],
  query: '',
  isWelcome: false,
};

export const app = (id) => state.apps.get(id);
export const appsOf = (page) => (state.library.pages[page] ?? []).map((at) => state.library.apps[at]);

/** Whether the user wants to see this part of the window. */
export function shows(part) {
  return !(state.settings.hiddenParts ?? []).some((hidden) => hidden.toLowerCase() === part.toLowerCase());
}

export function takeLibrary(library) {
  if (!library) return;
  state.library = library;
  state.apps = new Map(library.apps.map((one) => [one.id, one]));
  tell('library');
}

export function takeSettings(shown) {
  if (!shown) return;
  state.shown = shown;
  state.settings = shown.settings;
  tell('settings');
}

export const refreshLibrary = calmly(async () => takeLibrary(await call('library')), 60);

/** Shows at once what was chosen, and has it saved. */
export function change(wanted) {
  Object.assign(state.settings, wanted);
  tell('settings');
  return call('change_settings', { wanted });
}

// ---- Where the user is ---------------------------------------------------------------------------

export const ROWS = [
  ['home', 'Home', '\uE80F'], ['all', 'All apps', '\uE71D'], ['favorites', 'Favorites', '\uE734'], ['recent', 'Recent', '\uE81C'],
  ['frequent', 'Most used', '\uE9D9'], ['new', 'Newly added', '\uE710'], ['store', 'Get apps', '\uE896'], ['packs', 'Packs', '\uE7B8'],
  ['diary', 'PC diary', '\uE787'], ['uninstall', 'Uninstall', '\uE74D'], ['hidden', 'Hidden', '\uED1A'],
];

/** These fill the window themselves and search in themselves. */
export const OWN_PAGES = ['store', 'packs', 'diary', 'uninstall'];

export const partOf = (page) => (page.includes(':') ? page : `row:${page}`);

export function rowOf(page) {
  const [kind, id] = page.split(':');
  if (kind === 'collection') return state.library.collections.find((one) => one.id === id);
  if (kind === 'category') return state.library.categories.find((one) => one.id === id);
  const row = ROWS.find(([key]) => key === page);
  return row ? { id: row[0], name: T(row[1]), glyph: row[2] } : { id: page, name: T('Settings'), glyph: '\uE713' };
}

const exists = (page) => !page.includes(':') || rowOf(page) !== undefined;

const remember = calmly(() => {
  const { page, history, query, isWelcome } = state;
  call('remember', { page: { page, history: history.slice(-20), query, isWelcome } });
}, 400);

export function setQuery(query) {
  if (state.query === query) return;
  state.query = query;
  remember();
  tell('query');
}

export function navigate(page, { isBack = false, query = '' } = {}) {
  if (!exists(page)) page = 'home';
  if (page !== state.page) {
    if (!isBack) state.history.push(state.page);
    // The same words mean something else on another page, so they do not come along.
    if (OWN_PAGES.includes(page) || OWN_PAGES.includes(state.page) || page === 'settings') state.query = query;
    state.page = page;
    tell('page');
  }
  if (query !== state.query && query) setQuery(query);
  remember();
}

export function goBack() {
  while (state.history.length) {
    const page = state.history.pop();
    if (exists(page) && page !== state.page) {
      navigate(page, { isBack: true });
      return true;
    }
  }
  return false;
}

/** What was open may be gone. */
export function checkPage() {
  if (!exists(state.page)) navigate('home', { isBack: true });
}

export function welcome(isWelcome) {
  state.isWelcome = isWelcome;
  remember();
  tell('library');
}
