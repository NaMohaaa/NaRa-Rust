// Dialogs, one at a time except for the question whether to quit, and short messages at the bottom.

import { call } from './bridge.js';
import { glyph, h, put } from './dom.js';
import { closeMenus } from './menu.js';
import { T } from './text.js';

/** The last one is in front. */
const all = [];
let numbers = 0;
let closed = 0;

export const isDialogOpen = () => all.length > 0;

/** What waits for its turn, once no dialog is open. A moment later, because one question often follows another. */
let next = null;
export const whenFree = (work) => (next = work);
const free = () => setTimeout(() => !all.length && next?.(), 250);

/** Everything behind a dialog is out of reach, also the title bar. So it brings one of its own: the window can always be moved away. */
let makeBar = null;
export const setBar = (make) => (makeBar = make);

/**
 * Opens a dialog, or returns `null` while another one waits for an answer.
 *
 * - `title`, `body`: what it says.
 * - `confirm`, `other`, `cancel`: the words on its buttons. Those without words are not there.
 * - `isSafe`: Enter closes it instead of going on.
 * - `isDanger`: the button that goes on is red.
 * - `isBetterNot`: the bright button is the one that does not go on.
 * - `isFirm`: Escape does nothing, because the last button does more than close it.
 * - `width`: in pixels.
 * - `onConfirm`, `onOther`: may return false (or a promise of it) to keep it open.
 * - `onClose`: may return false to keep it open.
 * - `focus`: what gets the keyboard first. With `false`, no button does.
 * - `isOnTop`: it does not wait, but opens in front of the other one.
 *
 * `done` on the result is a promise of whether it went on.
 */
export function open(options) {
  if (all.length && !options.isOnTop) return null;
  closeMenus();
  const name = `dialog-title-${++numbers}`;
  const element = h('dialog.dialog', { 'aria-labelledby': name, tabIndex: -1 });
  let finish;
  const dialog = { element, done: new Promise((resolve) => (finish = resolve)), options: { ...options } };
  all.push(dialog);

  const title = h('h2', { id: name, dir: 'auto' });
  const content = h('div.content');
  const buttons = h('footer');
  element.append(title, content, buttons, ...(makeBar ? [makeBar()] : []));

  const end = (answer) => {
    if (dialog.isOver) return;
    all.splice(all.indexOf(dialog), 1);
    dialog.isOver = true;
    element.classList.add('leaving');
    element.close();
    element.remove();
    // An animation that ran meanwhile keeps the style from when the page was out of reach, and with it nothing there can be clicked.
    // A value that all inherit makes everything ask for its style again.
    document.body.style.setProperty('--dialogs', String(++closed));
    const below = all.at(-1);
    if (below && !below.element.contains(document.activeElement)) below.element.focus();
    finish(answer);
    if (!all.length) free();
  };
  const ask = async (work, answer) => {
    if (dialog.isBusy) return;
    dialog.isBusy = true;
    const isKept = (await work?.()) === false;
    dialog.isBusy = false;
    if (!isKept) end(answer);
  };
  dialog.close = end;
  dialog.confirm = () => ask(dialog.options.onConfirm, true);
  dialog.cancel = () => ask(dialog.options.onClose, false);
  const escape = () => dialog.options.cancel && !dialog.options.isFirm && dialog.cancel();

  const button = (role, words, kind, work, isOff) =>
    words && h(`button${kind}`, { onclick: work, disabled: !!isOff, data: { role } }, words);

  /**
   * Changes what it says. The body stays the same element unless there is a new one. The keyboard stays on its button. If that is gone,
   * it does not go to the one beside it: the next press was not meant for "Stop".
   */
  dialog.set = (more) => {
    const had = buttons.contains(document.activeElement) ? document.activeElement.dataset.role ?? 'aside' : null;
    const isNew = 'body' in more || !content.firstChild;
    Object.assign(dialog.options, more);
    const { options: now } = dialog;
    title.textContent = now.title;
    if (isNew) put(content, now.body);
    element.style.setProperty('--width', `${now.width ?? 440}px`);
    const main = button('main', now.confirm, now.isDanger ? '.danger' : now.isBetterNot ? '' : '.accent', dialog.confirm, now.isOff);
    const cancel = button('cancel', now.cancel, now.isBetterNot ? '.accent' : '', dialog.cancel);
    put(buttons, now.aside, button('other', now.other, '', async () => {
      if ((await now.onOther?.()) !== false) end(false);
    }), main, cancel);
    dialog.main = main;
    if (element.open && !element.contains(document.activeElement)) {
      const same = had && [...buttons.children].find((one) => one.dataset.role === had && !one.disabled);
      (same ?? element).focus();
    }
  };
  /** Nothing can be pressed until it is shown anew. */
  dialog.pause = () => {
    for (const one of buttons.children) one.disabled = true;
    element.focus();
  };
  dialog.setOff = (isOff) => {
    dialog.options.isOff = isOff;
    if (dialog.main) dialog.main.disabled = isOff;
  };
  dialog.focus = () => {
    const { focus, isSafe } = dialog.options;
    const safe = buttons.lastElementChild;
    const first = focus === false ? element : focus ?? (isSafe ? safe : dialog.main?.disabled === false ? dialog.main : safe);
    (first ?? element).focus?.();
  };

  dialog.set(options);
  document.body.append(element);
  element.addEventListener('cancel', (event) => {
    event.preventDefault();
    escape();
  });
  element.addEventListener('keydown', (event) => {
    event.stopPropagation();
    if (event.key === 'Escape') {
      event.preventDefault();
      escape();
      return;
    }
    const isField = event.target.matches('input:not([type=checkbox]):not([type=radio]):not([type=range])');
    if (event.key === 'Enter' && isField && !event.defaultPrevented && dialog.main && !dialog.main.disabled && !dialog.options.isSafe) {
      event.preventDefault();
      dialog.confirm();
    }
  });
  // The browser closes one that does not want to at the second try.
  element.addEventListener('close', () => {
    if (!dialog.isOver) element.showModal();
  });
  element.showModal();
  dialog.focus();
  return dialog;
}

/** A question with a yes and a no. */
export async function question(title, text, confirm, more = {}) {
  const body = (Array.isArray(text) ? text : [text]).map((one) => (typeof one === 'string' ? h('p', { dir: 'auto' }, one) : one));
  return (await open({ title, body, confirm, cancel: T('Cancel'), ...more })?.done) === true;
}

// ---- Fields ------------------------------------------------------------------------------------

export function field(label, input, note) {
  return h('label.field', {}, h('span.label', {}, label), input, note);
}

export const textbox = (values = {}) => h('input.box', { type: 'text', spellcheck: false, autocomplete: 'off', dir: 'auto', ...values });

export function tick(label, values = {}) {
  const box = h('input', { type: 'checkbox', ...values });
  const whole = h('label.check', {}, box, h('span', { dir: 'auto' }, label));
  whole.box = box;
  return whole;
}

export function toggle(isOn, work, label) {
  return h('input.switch', { type: 'checkbox', role: 'switch', checked: isOn, 'aria-label': label, onchange: (event) => work(event.target.checked) });
}

/** `choices` are pairs of value and words. */
export function chooser(choices, value, work, label) {
  const element = h('select.box', { 'aria-label': label, onchange: () => work(choices[element.selectedIndex][0]) },
    choices.map(([key, words]) => h('option', { value: String(key), selected: key === value }, words)));
  return element;
}

export const waiting = (text) => h('div.waiting', {}, h('span.ring', { 'aria-hidden': 'true' }), h('p', { dir: 'auto', role: 'status' }, text));

// ---- Messages ----------------------------------------------------------------------------------

const SIGNS = { info: '\uE946', success: '\uE73E', error: '\uE783' };
const place = h('div.notices', { 'aria-live': 'polite' });
let leaving = 0;

export const noticePlace = () => place;

export function notice({ kind, text, action }) {
  clearTimeout(leaving);
  const hide = () => {
    clearTimeout(leaving);
    element.classList.add('leaving');
    setTimeout(() => element.remove(), 180);
  };
  const element = h(`div.notice.${kind}`, {},
    glyph(SIGNS[kind] ?? SIGNS.info),
    h('p', { dir: 'auto' }, text),
    action && h('button.quiet.strong', {
      onclick: () => {
        hide();
        typeof action.run === 'function' ? action.run() : call('notice_action', { id: action[0] });
      },
    }, action.text ?? action[1]),
    h('button.quiet.icon', { 'aria-label': T('Dismiss'), title: T('Dismiss'), onclick: hide }, glyph('\uE711')));
  // On top of an open dialog.
  (all.at(-1)?.element ?? document.body).append(place);
  put(place, element);
  const stay = kind === 'error' || action ? 10_000 : 6_000;
  const count = () => (leaving = setTimeout(hide, stay));
  element.addEventListener('pointerenter', () => clearTimeout(leaving));
  element.addEventListener('pointerleave', count);
  element.addEventListener('focusin', () => clearTimeout(leaving));
  count();
}
