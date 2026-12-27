// Dialogs, one at a time, and short messages at the bottom.

import { call } from './bridge.js';
import { glyph, h, put } from './dom.js';
import { closeMenus } from './menu.js';
import { T } from './text.js';

let current = null;

export const isDialogOpen = () => current !== null;

/**
 * Opens a dialog, or returns `null` while another one waits for an answer.
 *
 * - `title`, `body`: what it says.
 * - `confirm`, `other`, `cancel`: the words on its buttons. Those without words are not there.
 * - `isSafe`: Enter closes it instead of going on.
 * - `isDanger`: the button that goes on is red.
 * - `width`: in pixels.
 * - `onConfirm`, `onOther`: may return false (or a promise of it) to keep it open.
 * - `onClose`: may return false to keep it open.
 * - `focus`: what gets the keyboard first.
 *
 * `done` on the result is a promise of whether it went on.
 */
export function open(options) {
  if (current) return null;
  closeMenus();
  const element = h('dialog.dialog', { 'aria-labelledby': 'dialog-title' });
  let finish;
  const dialog = { element, done: new Promise((resolve) => (finish = resolve)), options: { ...options } };
  current = dialog;

  const title = h('h2', { id: 'dialog-title', dir: 'auto' });
  const content = h('div.content');
  const buttons = h('footer');
  element.append(title, content, buttons);

  const end = (answer) => {
    if (current !== dialog) return;
    current = null;
    dialog.isOver = true;
    element.classList.add('leaving');
    element.close();
    element.remove();
    finish(answer);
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

  const button = (words, kind, work, isOff) =>
    words && h(`button${kind}`, { onclick: work, disabled: !!isOff }, words);

  /** Changes what it says. The body stays the same element unless there is a new one. */
  dialog.set = (more) => {
    const hadFocus = buttons.contains(document.activeElement);
    const isNew = 'body' in more || !content.firstChild;
    Object.assign(dialog.options, more);
    const { options: now } = dialog;
    title.textContent = now.title;
    if (isNew) put(content, now.body);
    element.style.setProperty('--width', `${now.width ?? 440}px`);
    const main = button(now.confirm, now.isDanger ? '.danger' : '.accent', dialog.confirm, now.isOff);
    const cancel = button(now.cancel, '', dialog.cancel);
    put(buttons, now.aside, button(now.other, '', async () => {
      if ((await now.onOther?.()) !== false) end(false);
    }), main, cancel);
    dialog.main = main;
    if (hadFocus || !element.contains(document.activeElement)) dialog.focus();
  };
  dialog.setOff = (isOff) => {
    dialog.options.isOff = isOff;
    if (dialog.main) dialog.main.disabled = isOff;
  };
  dialog.focus = () => {
    const { focus, isSafe } = dialog.options;
    const safe = buttons.lastElementChild;
    const first = focus ?? (isSafe ? safe : dialog.main?.disabled === false ? dialog.main : safe);
    (first ?? element).focus?.();
  };

  dialog.set(options);
  document.body.append(element);
  element.addEventListener('cancel', (event) => {
    event.preventDefault();
    if (dialog.options.cancel) dialog.cancel();
  });
  element.addEventListener('keydown', (event) => {
    event.stopPropagation();
    if (event.key === 'Escape') {
      event.preventDefault();
      if (dialog.options.cancel) dialog.cancel();
      return;
    }
    const isField = event.target.matches('input:not([type=checkbox]):not([type=radio]):not([type=range])');
    if (event.key === 'Enter' && isField && !event.defaultPrevented && dialog.main && !dialog.main.disabled && !dialog.options.isSafe) {
      event.preventDefault();
      dialog.confirm();
    }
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
  (document.querySelector('dialog[open]') ?? document.body).append(place);
  put(place, element);
  const stay = kind === 'error' || action ? 10_000 : 6_000;
  const count = () => (leaving = setTimeout(hide, stay));
  element.addEventListener('pointerenter', () => clearTimeout(leaving));
  element.addEventListener('pointerleave', count);
  element.addEventListener('focusin', () => clearTimeout(leaving));
  count();
}
