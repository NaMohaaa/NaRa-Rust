// The main window.

import { call, on } from './bridge.js';
import { createDiary } from './diary.js';
import { isDialogOpen, notice, noticePlace, question } from './dialogs.js';
import { glyph, h, put } from './dom.js';
import { feel, light, setVisible } from './fire.js';
import { createLibrary } from './library.js';
import { isMenuOpen } from './menu.js';
import { createPacks, openPack } from './packs.js';
import { createSettings } from './settings.js';
import { createSidebar } from './sidebar.js';
import { checkPage, goBack, navigate, OWN_PAGES, refreshLibrary, setQuery, state, takeLibrary, takeSettings, tell, watch } from './state.js';
import { createStore } from './store.js';
import { setTexts, T } from './text.js';
import { dress, names } from './theme.js';
import { createUninstall, showStep } from './uninstall.js';
import { listenForUpdates } from './update.js';

const MAKERS = { settings: createSettings, store: createStore, packs: createPacks, diary: createDiary, uninstall: createUninstall };
const made = new Map();

/** Pages are made when they are first opened. All lists of apps share one. */
function pageOf(name) {
  const key = MAKERS[name] ? name : 'library';
  if (!made.has(key)) made.set(key, (MAKERS[key] ?? createLibrary)());
  return made.get(key);
}

let shown = null;
let stage;
let bars;
let search;

const currentPage = () => pageOf(state.page);

function drawPage() {
  const page = currentPage();
  if (page !== shown) {
    shown?.hide?.();
    if (shown) shown.element.hidden = true;
    shown = page;
    page.element.hidden = false;
    if (!page.element.isConnected) stage.append(page.element);
    put(bars, page.bar);
  }
  stage.scrollTo(0, 0);
  // Begins its way in again, also when only the list in it has changed.
  page.element.getAnimations().forEach((one) => one.cancel());
  if (!document.documentElement.hasAttribute('data-calm')) {
    page.element.animate([{ opacity: 0, transform: 'translateY(10px)' }, { opacity: 1, transform: 'none' }], { duration: 180, easing: 'cubic-bezier(.2,.8,.2,1)' });
  }
  page.show();
  drawSearch();
}

// ---- The search box ----------------------------------------------------------------------------

function drawSearch() {
  const { input, key, clear } = search;
  if (input.value !== state.query) input.value = state.query;
  const hint = shown?.hint?.() ?? T('Search apps, makers or categories');
  input.placeholder = hint;
  input.setAttribute('aria-label', hint);
  key.hidden = !!state.query;
  clear.hidden = !state.query;
}

function makeSearch() {
  const input = h('input', { type: 'text', spellcheck: false, autocomplete: 'off', dir: 'auto', role: 'searchbox' });
  const key = h('kbd', { dir: 'ltr' }, 'Ctrl F');
  const clear = h('button.quiet.icon.small', { hidden: true, title: T('Clear'), 'aria-label': T('Clear'), onclick: () => (setQuery(''), input.focus()) }, glyph('\uE711'));
  const element = h('div.search', {}, glyph('\uE721'), input, key, clear);
  input.addEventListener('input', () => {
    // There is nothing to search in on the settings, so that finds apps.
    if (state.page === 'settings' && input.value) {
      const text = input.value;
      navigate('home');
      setQuery(text);
      input.focus();
      return;
    }
    setQuery(input.value);
  });
  input.addEventListener('keydown', (event) => {
    const isLibrary = !OWN_PAGES.includes(state.page) && state.page !== 'settings';
    const page = currentPage();
    const by = { ArrowDown: 1, ArrowUp: -1, PageDown: 6, PageUp: -6 }[event.key];
    if (event.key === 'Escape') {
      if (state.query) setQuery('');
      else page.focus();
    } else if (isLibrary && state.query.trim() && by) page.moveChoice(by);
    else if (event.key === 'ArrowDown') page.focus();
    else if (isLibrary && event.key === 'Enter') page.openChoice(event.ctrlKey);
    else if (!by) return;
    event.preventDefault();
    event.stopPropagation();
  });
  return { element, input, key, clear };
}

function focusSearch() {
  search.input.focus();
  search.input.select();
}

// ---- The window --------------------------------------------------------------------------------

function makeTitleBar() {
  const frame = (sign, words, action, extra = '') => h(`button.caption${extra}`, { tabIndex: -1, title: words, 'aria-label': words, onclick: () => call('frame', { action }) }, glyph(sign));
  // The words that Windows itself uses for them are not known here, so the signs have to do for the eye, and these for the ear.
  const maximize = frame('\uE922', T('Maximize'), 'maximize');
  const bar = h('header.titlebar', {},
    h('div.brand', {}, light(h('canvas.flame')), h('span.word', { dir: 'ltr' }, 'NaRa')),
    h('div.search-room', {}, search.element),
    h('div.captions', { dir: 'ltr' }, frame('\uE921', T('Minimize'), 'minimize', '.minimize'), maximize, frame('\uE8BB', T('Close'), 'close', '.close')));
  let isDouble = 0;
  bar.addEventListener('pointerdown', (event) => {
    if (event.button !== 0 || event.target.closest('button, input, .search')) return;
    event.preventDefault();
    document.activeElement?.blur?.();
    if (event.timeStamp - isDouble < 400) {
      isDouble = 0;
      call('frame', { action: 'maximize' });
    } else {
      isDouble = event.timeStamp;
      call('frame', { action: 'drag' });
    }
  });
  on('maximized', (isMaximized) => {
    put(maximize, glyph(isMaximized ? '\uE923' : '\uE922'));
    document.documentElement.toggleAttribute('data-maximized', isMaximized);
  });
  on('focused', (isFocused) => document.documentElement.toggleAttribute('data-idle', !isFocused));
  return bar;
}

const isTyping = (element) => element?.matches?.('input:not([type=checkbox]):not([type=radio]), textarea, select');

function keys(event) {
  if (isDialogOpen() || isMenuOpen() || 'recording' in document.body.dataset) return;
  const key = event.key.toLowerCase();
  const isCtrl = event.ctrlKey && !event.altKey;
  if (isCtrl && ['f', 'k', 'l'].includes(key)) focusSearch();
  else if (isCtrl && event.code === 'Comma') navigate('settings');
  else if (event.key === 'F5') call('rescan');
  else if (event.altKey && event.key === 'ArrowLeft') goBack();
  else if (event.key === 'Escape' && !isTyping(event.target)) {
    if (!currentPage().clearSelection?.() && !goBack()) navigate('home');
  } else if ([...event.key].length === 1 && event.key !== ' ' && !event.ctrlKey && !event.altKey && !event.metaKey && !isTyping(event.target) && state.page !== 'settings') {
    // Whoever begins to type wants to find something. The letter itself still arrives.
    search.input.focus();
    return;
  } else return;
  event.preventDefault();
}

async function askToQuit(isInstalling) {
  const text = isInstalling
    ? T('NaRa is still installing apps. If it quits now, the one it is working on may stay incomplete, and the ones after it are not installed.')
    : T('NaRa is still uninstalling apps. If it quits now, the uninstaller that is open goes on by itself, but nothing after it is removed.');
  const cancel = isInstalling ? T('Keep installing') : T('Keep uninstalling');
  if (await question(T('Quit NaRa now?'), text, T('Quit NaRa'), { cancel, isSafe: true })) call('quit_anyway');
}

function listen() {
  on('library', refreshLibrary);
  on('settings', takeSettings);
  on('update', (update) => {
    state.update = update;
    tell('update');
  });
  on('packs', () => tell('packs'));
  on('diary', () => tell('diary'));
  on('job', (item) => tell('job', item));
  on('notice', notice);
  on('launching', (id) => tell('launching', id));
  on('uninstall', showStep);
  on('ask-to-quit', askToQuit);
  on('go', (page) => navigate(page));
  on('open-pack', openPack);
  on('load', (load) => {
    feel(load);
    tell('load');
  });
  on('visible', (isVisible) => {
    setVisible(isVisible);
    if (isVisible) refreshLibrary();
  });
  // What was searched for yesterday is in the way today.
  on('closed', () => {
    setQuery('');
    if (!isDialogOpen() && OWN_PAGES.includes(state.page)) navigate('home');
  });
  on('drag', (isOver) => document.body.toggleAttribute('data-receiving', isOver));
  listenForUpdates();

  watch('page', drawPage);
  watch('query', () => {
    drawSearch();
    currentPage().query?.();
  });
  watch('library', () => {
    names();
    checkPage();
    shown?.refresh();
  });
  watch('settings', () => {
    dress();
    if (state.page !== 'settings') shown?.refresh();
  });
}

/** What came while there was no page to hear it. */
function catchUp(missed) {
  const works = {
    go: (page) => navigate(page), 'open-pack': openPack, notice, 'ask-to-quit': askToQuit, 'open-update': () => tell('open-update'),
  };
  for (const [name, news] of missed) works[name]?.(news);
}

async function start() {
  const boot = await call('boot');
  if (!boot) return;
  setTexts(boot.texts ? JSON.parse(boot.texts) : null);
  const root = document.documentElement;
  [root.lang, root.dir] = boot.isArabic ? ['ar', 'rtl'] : ['en', 'ltr'];
  state.version = boot.version;
  state.update = boot.update;
  takeSettings(boot.settings);
  takeLibrary(boot.library);
  const { page = 'home', history = [], query = '', isWelcome = boot.isFirstRun } = boot.page ?? {};
  Object.assign(state, { page, history, query, isWelcome });
  dress();

  stage = h('main.stage', { tabIndex: -1 });
  bars = h('div.bars');
  search = makeSearch();
  const receive = h('div.receive', { 'aria-hidden': 'true' }, glyph('\uE710', '.big'), h('p', {}, T('Add to NaRa')));
  document.body.append(makeTitleBar(), createSidebar(), h('div.content-room', {}, stage, bars), noticePlace(), receive);
  checkPage();
  drawPage();
  listen();
  if (boot.uninstall) showStep(boot.uninstall);

  addEventListener('keydown', keys);
  // The button for "back" on many mice.
  addEventListener('mouseup', (event) => event.button === 3 && (event.preventDefault(), goBack()));
  addEventListener('contextmenu', (event) => {
    if (!isTyping(event.target)) event.preventDefault();
  });
  // Two frames later everything is painted, and the window can be shown.
  requestAnimationFrame(() => requestAnimationFrame(() => {
    call('ready');
    catchUp(boot.missed);
  }));
}

start();
