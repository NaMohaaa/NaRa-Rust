// Uninstalling: the page where apps are ticked, and the dialogs of the way through it. The Rust side decides every step.

import { appEntries } from './apps.js';
import { Ash, HEIGHT, WIDTH } from './ash.js';
import { call } from './bridge.js';
import { plateColor, letterOf } from './colors.js';
import { open } from './dialogs.js';
import { calmly, glyph, h, keyed, put, say } from './dom.js';
import { appIcon, sourceOf } from './icons.js';
import { emptyPage } from './library.js';
import { showAt } from './menu.js';
import { app, appsOf, state } from './state.js';
import { N, T } from './text.js';

export function createUninstall() {
  const ticked = new Set();
  const list = h('div.items');
  const nothing = h('div');
  const uninstall = h('button', { onclick: () => uninstallApps([...ticked], false) });
  const burnWords = h('span');
  const burn = h('button.accent', { onclick: () => uninstallApps([...ticked], true) }, glyph('\uECAD'), burnWords);
  const bar = h('div.bar', { hidden: true }, uninstall, burn, h('button.quiet', { onclick: () => (ticked.clear(), draw()) }, T('Clear')));
  const count = h('span.count', { role: 'status' });
  const element = h('div.page.uninstall', {},
    h('header.head', {}, h('div.names', {}, h('h1', { tabIndex: -1 }, T('Uninstall')), count)),
    h('p.intro', {}, T('Tick the apps you no longer need. NaRa asks before anything happens.'), ' ',
      T('“Uninstall” runs their own uninstallers. “Burn” also clears away what they leave behind.')),
    list, nothing);

  function make() {
    const box = h('input', { type: 'checkbox' });
    const icon = h('span.lift');
    const name = h('span.name', { dir: 'auto' });
    const about = h('span.about', { dir: 'auto' });
    const card = h('label.item.choice', {}, box, icon, h('span.two', {}, name, about));
    card.parts = { box, icon, name, about };
    box.addEventListener('change', () => {
      if (box.checked) ticked.add(card.dataset.key);
      else ticked.delete(card.dataset.key);
      drawBar();
    });
    card.addEventListener('contextmenu', async (event) => {
      event.preventDefault();
      const { button, clientX, clientY, target } = event;
      showAt({ button, clientX, clientY, target, preventDefault() {}, stopPropagation() {} }, await appEntries([card.dataset.key]));
    });
    return card;
  }

  function drawBar() {
    const hadFocus = bar.contains(document.activeElement);
    bar.hidden = !ticked.size;
    say(uninstall, N(ticked.size, 'Uninstall {0} app', 'Uninstall {0} apps'));
    say(burnWords, N(ticked.size, 'Burn {0} app', 'Burn {0} apps'));
    if (bar.hidden && hadFocus) focus();
  }

  const has = (text, part) => text?.toLocaleLowerCase().includes(part);

  function draw() {
    const text = state.query.trim();
    const part = text.toLocaleLowerCase();
    const all = appsOf('uninstall');
    const ids = new Set(all.map((one) => one.id));
    for (const id of ticked) if (!ids.has(id)) ticked.delete(id);
    const apps = part ? all.filter((one) => has(one.name, part) || has(one.original, part) || has(one.about, part)) : all;
    say(count, N(apps.length, '{0} app', '{0} apps'));
    keyed(list, apps, (one) => one.id, make, (card, one) => {
      const { box, icon, name, about } = card.parts;
      if (!icon.firstChild) icon.append(appIcon(one, 40));
      say(name, one.name);
      say(about, one.about);
      box.checked = ticked.has(one.id);
      box.setAttribute('aria-label', T('Choose {0}', one.name));
    });
    const isFinding = state.library.isScanning && !state.library.apps.length;
    put(nothing, !apps.length && emptyPage(text ? '\uE721' : '\uE74D',
      isFinding ? T('Finding your apps') : text ? T('Nothing found for “{0}”', text) : T('No apps to uninstall'),
      isFinding ? T('The first scan takes a few seconds. Apps appear here as soon as it is done.') : text ? T('Try part of the name, or the name of the maker.') : ''));
    drawBar();
  }

  const focus = () => (list.querySelector('input') ?? element.querySelector('h1')).focus({ preventScroll: true });
  return {
    element, bar, focus,
    show: draw,
    refresh: draw,
    query: calmly(draw, 40),
    hide: () => ticked.clear(),
    hint: () => T('Look for an app to uninstall'),
  };
}

/** What the apps look like. Soon they are gone from the library, and their pictures with them. */
const kept = new Map();
const looks = (id) => kept.get(id) ?? app(id);

async function pictureOf(one) {
  const image = new Image();
  image.crossOrigin = 'anonymous';
  image.src = one ? sourceOf(one) : '';
  await image.decode();
  return image;
}

export function uninstallApps(ids, burn) {
  for (const id of ids) {
    const one = app(id);
    if (!one) continue;
    const picture = burn ? pictureOf(one) : null;
    picture?.catch(() => {}); // it is asked again when it burns
    kept.set(id, { ...one, picture });
  }
  call('uninstall', { ids, burn });
}

// ---- The icons that burn -----------------------------------------------------------------------

const MOST_POINTS = 128;
const FRAME = 33;
/** In milliseconds. What the uninstalling has to say does not wait any longer for a picture. */
const PATIENCE = 3000;
const inTime = (work) => Promise.race([work, new Promise((_, stop) => setTimeout(() => stop(new Error('Too late')), PATIENCE))]);

/** The icon of an app that lies there until it is lit, burns while the work goes on, and is ash after `finish`. */
class Burning {
  constructor(id, side) {
    this.canvas = h('canvas.burning', { 'aria-hidden': 'true', style: { width: `${side * WIDTH}px`, height: `${side * HEIGHT}px` } });
    this.over = new Promise((done) => (this.end = done));
    this.ready = this.prepare(id, Math.round(Math.min(side * devicePixelRatio, MOST_POINTS)));
  }

  async prepare(id, side) {
    const canvas = new OffscreenCanvas(side, side);
    const brush = canvas.getContext('2d', { willReadFrequently: true });
    const known = looks(id);
    const name = known?.name ?? '';
    try {
      brush.drawImage(await inTime(known?.picture ?? pictureOf(known)), 0, 0, side, side);
    } catch {
      // An app without a picture is shown as its first letter, so that is what burns.
      brush.fillStyle = plateColor(name);
      brush.beginPath();
      brush.roundRect(0, 0, side, side, side * 0.21);
      brush.fill();
      brush.fillStyle = '#fff';
      brush.font = `600 ${side * 0.42}px "Segoe UI Variable Display", "Segoe UI"`;
      brush.textAlign = 'center';
      brush.textBaseline = 'middle';
      brush.fillText(letterOf(name), side / 2, side / 2);
    }
    this.ash = new Ash(brush.getImageData(0, 0, side, side).data, side);
    [this.canvas.width, this.canvas.height] = [this.ash.width, this.ash.height];
    this.brush = this.canvas.getContext('2d');
    this.picture = this.brush.createImageData(this.ash.width, this.ash.height);
    this.draw(0);
  }

  draw(now) {
    this.ash.draw(now, this.picture.data);
    this.brush.putImageData(this.picture, 0, 0);
  }

  async light() {
    await this.ready;
    if (this.timer || !state.settings.animations) return;
    this.begun = performance.now();
    this.timer = setInterval(() => {
      const now = (performance.now() - this.begun) / 1000;
      if (this.isFinishing) this.ash.finish(now);
      if ((!document.hidden && this.canvas.isConnected) || this.ash.isOver(now)) this.draw(now);
      if (this.ash.isOver(now) || (!this.canvas.isConnected && this.isFinishing)) this.stop();
    }, FRAME);
  }

  stop() {
    clearInterval(this.timer);
    this.end();
  }

  /** Done when the ash lies still. */
  async finish() {
    this.isFinishing = true;
    await this.ready;
    if (!state.settings.animations) {
      this.draw(Infinity);
      this.end();
    } else {
      this.light();
    }
    return this.over;
  }
}

// ---- The steps ---------------------------------------------------------------------------------

const burnings = new Map();
let dialog = null;
let shownId = null;
/** The list in the step that is shown. */
let picks = null;

const burning = (id, side) => {
  if (!burnings.has(id)) burnings.set(id, new Burning(id, side));
  return burnings.get(id);
};

function pickList(part, update) {
  const picks = [];
  const sizes = [];
  const lines = part.groups.map((group) => h('section', {},
    group.name && h('h3', { dir: 'auto' }, group.name),
    group.items.map((item) => {
      const box = h('input', { type: 'checkbox', checked: item.isTicked, 'aria-label': `${item.label}: ${item.place}` });
      picks.push({ box, item, group });
      box.addEventListener('change', () => {
        // What is of use only as long as the program is there goes or stays with it.
        if (item.isHome) for (const other of picks) if (other.group === group && other.item.follows) other.box.checked = box.checked;
        update();
      });
      const size = h('span.used', { dir: 'auto' }, item.size);
      sizes.push(size);
      return h('label.pick', {}, box, h('span.two', {}, h('span.name', { dir: 'auto' }, item.label), h('span.path', { dir: 'ltr' }, item.place)), size);
    }),
    group.notes.map((note) => h('p.quiet-text', { dir: 'auto' }, note))));
  const element = h('div.picks', {}, lines);
  element.ticks = () => picks.flatMap(({ box }, at) => (box.checked ? [at] : []));
  /** The sizes come in while the user is choosing already, so nothing else changes with them. */
  element.resize = (groups) => groups.flatMap((group) => group.items).forEach((item, at) => say(sizes[at], item.size ?? ''));
  return element;
}

function drawPart(part, update) {
  switch (part.kind) {
    case 'text': return h('p', { dir: 'auto' }, part.text);
    case 'note': return h('p.quiet-text', { dir: 'auto' }, part.text);
    case 'waiting': {
      const fire = part.burning && burning(part.burning, 96);
      fire?.light();
      return h('div.waiting', {}, fire ? fire.canvas : h('span.ring', { 'aria-hidden': 'true' }), h('p', { role: 'status', dir: 'auto' }, part.text));
    }
    case 'progress': return h('div.progress', {}, h('p', { role: 'status', dir: 'auto' }, part.text), h('progress', { max: part.all, value: part.done, 'aria-hidden': 'true' }));
    case 'apps': return h('div.lines.app-rows', {}, part.rows.map((row, at) => {
      const known = looks(row.id);
      return h('div.line-row', { class: at === part.now ? 'now' : '' }, known && appIcon(known, 28),
        h('span.name', { dir: 'auto' }, row.name), h('span.quiet-text', { dir: 'auto' }, row.state));
    }));
    case 'picks': return pickList(part, update);
    case 'lines': return h('div.report', { tabIndex: 0 }, part.lines.map((line) =>
      (line.kind === 'heading' ? h('h3', { dir: 'auto' }, line.text) : h(line.kind === 'path' ? 'p.path' : 'p.quiet-text', { dir: line.kind === 'path' ? 'ltr' : 'auto' }, line.text))));
    case 'ash': {
      const side = part.apps.length > 1 ? 56 : 96;
      const fires = part.apps.map((id) => burning(id, side));
      const space = h('p.space', { role: 'status', dir: 'auto' });
      Promise.all(fires.map((one) => one.finish())).then(() => say(space, part.space ?? ''));
      return h('div.ashes', {}, h('div.fires-row', {}, fires.map((one) => one.canvas)), part.text && h('p', { dir: 'auto' }, part.text), space);
    }
    default: return null;
  }
}

/** Shows a step, or closes the dialog when there is none any more. */
export function showStep(step) {
  if (!step) {
    shownId = null;
    picks = null;
    dialog?.close(false);
    dialog = null;
    burnings.forEach((one) => one.stop());
    burnings.clear();
    kept.clear();
    return;
  }
  const isSame = shownId === step.id;
  const isThere = dialog && !dialog.isOver;
  if (isSame && isThere && picks) {
    picks.resize(step.parts.find((part) => part.kind === 'picks').groups);
    return;
  }
  picks = null;
  let isAnswered = false;
  const answer = (confirm) => {
    if (isAnswered) return false;
    isAnswered = !step.stays;
    call('uninstall_answer', { answer: { step: step.id, confirm, ticks: picks?.ticks() ?? [] } });
    // The next step replaces this one, or tells it to close. Until then there is nothing more to decide.
    if (isAnswered) dialog.pause();
    return false;
  };
  const recount = () => {
    if (isAnswered) return;
    const count = picks.ticks().length;
    dialog.set({ confirm: N(count, 'Remove {0} item', 'Remove {0} items'), isOff: count === 0 });
  };
  const parts = step.parts.map((part) => {
    const element = drawPart(part, recount);
    if (part.kind === 'picks') picks = element;
    return element;
  });
  const wanted = {
    title: step.title,
    body: parts,
    confirm: step.confirm,
    cancel: step.cancel,
    isSafe: !step.isConfirmFirst,
    isOff: false,
    width: step.parts.some((part) => ['picks', 'lines', 'apps'].includes(part.kind)) ? 560 : 460,
    onConfirm: () => answer(true),
    onClose: () => answer(false),
  };
  shownId = step.id;
  if (isThere) {
    const scroll = dialog.element.querySelector('.content').scrollTop;
    dialog.set(wanted);
    if (isSame) dialog.element.querySelector('.content').scrollTop = scroll;
    else dialog.focus();
  } else {
    dialog = open(wanted);
    // Another question is open. This one waits until that is answered.
    if (!dialog) setTimeout(() => shownId === step.id && !dialog && showStep(step), 400);
  }
  if (picks && dialog) recount();
}

