// Menus: for the right mouse button, and under buttons.

import { glyph, h } from './dom.js';
import { isArabic } from './text.js';

/**
 * An entry: { text, sign, keys, run, isOff, isTicked (true or false for a tick), isChosen (for one of several), color, inside (more entries) }.
 * `null` between two makes a line.
 */
let open = [];

export const isMenuOpen = () => open.length > 0;

export function closeMenus(from = 0) {
  const closed = open.splice(from);
  closed.forEach(({ element }) => {
    clearTimeout(element.timer);
    element.remove();
  });
  if (from === 0 && closed.length) {
    removeEventListener('pointerdown', outside, true);
    removeEventListener('blur', away);
    removeEventListener('resize', leave);
    removeEventListener('wheel', outside, true);
    // Back to where the menu was called.
    const { before } = closed[0];
    if (before?.isConnected && (document.activeElement === document.body || !document.activeElement)) before.focus({ preventScroll: true });
  }
}

const leave = () => closeMenus();

/** In milliseconds. */
const BACK_BY_THEN = 250;

/**
 * Who presses an entry with a screen reader or by voice takes the keyboard away from the page for a moment, before the press arrives.
 * So the menu closes only when the user has really gone to another window.
 */
function away() {
  setTimeout(() => document.hasFocus() || closeMenus(), BACK_BY_THEN);
}

function outside(event) {
  if (!open.some(({ element }) => element.contains(event.target))) closeMenus();
}

/** Without lines at the ends or two in a row. */
function tidied(entries) {
  const kept = [];
  for (const entry of entries) {
    if (entry === false || entry === undefined) continue;
    if (entry === null && (kept.length === 0 || kept.at(-1) === null)) continue;
    kept.push(entry);
  }
  while (kept.at(-1) === null) kept.pop();
  return kept;
}

function build(entries, level) {
  const element = h('div.menu', { role: 'menu', tabIndex: -1 });
  const hasTicks = entries.some((entry) => entry && (entry.isTicked !== undefined || entry.isChosen !== undefined));
  for (const entry of entries) {
    if (entry === null) {
      element.append(h('hr'));
      continue;
    }
    const isTick = entry.isTicked !== undefined;
    const isChoice = entry.isChosen !== undefined;
    const isOn = entry.isTicked || entry.isChosen;
    const item = h(
      'button.entry',
      {
        role: isTick ? 'menuitemcheckbox' : isChoice ? 'menuitemradio' : 'menuitem',
        tabIndex: -1,
        disabled: entry.isOff,
        'aria-checked': isTick || isChoice ? String(!!isOn) : null,
        'aria-haspopup': entry.inside ? 'menu' : null,
      },
      hasTicks && glyph(isOn ? (isChoice ? '\uE915' : '\uE73E') : '', '.tick'),
      entry.color ? h('span.dot', { style: { background: entry.color } }) : glyph(entry.sign ?? ''),
      h('span.words', { dir: 'auto' }, entry.text),
      entry.keys && h('kbd', { dir: 'ltr' }, entry.keys),
      entry.inside && glyph(isArabic() ? '\uE76B' : '\uE76C', '.more'),
    );
    const enter = () => {
      if (open[level]?.element !== element) return;
      closeMenus(level + 1);
      if (entry.inside) show(entry.inside, item, level + 1);
    };
    item.addEventListener('pointerenter', () => {
      item.focus({ preventScroll: true });
      clearTimeout(element.timer);
      element.timer = setTimeout(enter, 160);
    });
    item.addEventListener('click', () => {
      if (entry.inside) {
        enter();
        open.at(-1).element.querySelector('.entry')?.focus();
        return;
      }
      closeMenus();
      entry.run();
    });
    element.append(item);
  }
  element.addEventListener('keydown', (event) => keys(event, element, level));
  element.addEventListener('contextmenu', (event) => event.preventDefault());
  return element;
}

function keys(event, element, level) {
  event.stopPropagation();
  const items = [...element.querySelectorAll('.entry:not(:disabled)')];
  const at = items.indexOf(document.activeElement);
  const [into, out] = isArabic() ? ['ArrowLeft', 'ArrowRight'] : ['ArrowRight', 'ArrowLeft'];
  const go = (to) => items.at(to % items.length)?.focus();
  switch (event.key) {
    case 'ArrowDown': go(at + 1); break;
    case 'ArrowUp': go(at <= 0 ? -1 : at - 1); break;
    case 'Home': go(0); break;
    case 'End': go(-1); break;
    case 'Tab': closeMenus(); break;
    case 'Escape':
    case out:
      if (event.key !== 'Escape' && level === 0) return;
      open[level - 1]?.element.querySelector('[data-open]')?.focus();
      closeMenus(level);
      break;
    case into:
      if (document.activeElement.getAttribute('aria-haspopup')) document.activeElement.click();
      break;
    case 'Enter':
    case ' ': document.activeElement.click(); break;
    default: {
      if (event.key.length !== 1 || event.ctrlKey || event.altKey) return;
      const letter = event.key.toLocaleLowerCase();
      const after = [...items.slice(at + 1), ...items.slice(0, at + 1)];
      after.find((item) => item.querySelector('.words').textContent.trim().toLocaleLowerCase().startsWith(letter))?.focus();
    }
  }
  event.preventDefault();
}

/** `where` is a point { x, y } or the element the menu belongs to. */
export function show(entries, where, level = 0) {
  const before = document.activeElement;
  closeMenus(level);
  const wanted = tidied(entries);
  if (!wanted.length) return;
  const element = build(wanted, level);
  // On top of an open dialog, which would cover it otherwise.
  ([...document.querySelectorAll('dialog[open]')].at(-1) ?? document.body).append(element);
  if (level === 0) {
    addEventListener('pointerdown', outside, true);
    addEventListener('wheel', outside, true);
    addEventListener('blur', away);
    addEventListener('resize', leave);
  }
  open[level] = { element, before };
  place(element, where, level);
  const parent = open[level - 1]?.element;
  parent?.querySelector('[data-open]')?.removeAttribute('data-open');
  if (level > 0) where.dataset.open = '';
  if (level === 0) element.focus({ preventScroll: true });
}

function place(element, where, level) {
  const { offsetWidth: width, offsetHeight: height } = element;
  const isMirrored = isArabic();
  let { x, y } = where;
  if (where instanceof Element) {
    const box = where.getBoundingClientRect();
    if (level > 0) {
      const [before, after] = [box.left - width + 4, box.right - 4];
      x = isMirrored ? (before > 4 ? before : after) : after + width < innerWidth ? after : before;
      y = box.top - 5;
    } else {
      x = isMirrored ? box.left : box.left;
      if (isMirrored) x = box.right - width;
      y = box.bottom + 4;
      if (y + height > innerHeight - 6 && box.top - height - 4 > 6) y = box.top - height - 4;
    }
  } else if (isMirrored) {
    x -= width;
  }
  const keep = (at, size, room) => Math.max(6, Math.min(at, room - size - 6));
  element.style.left = `${keep(x, width, innerWidth)}px`;
  element.style.top = `${keep(y, height, innerHeight)}px`;
}

/** Opens a menu where the pointer is, or at the element when it was called with a key. */
export function showAt(event, entries) {
  event.preventDefault();
  event.stopPropagation();
  const isByKey = event.button !== 2 && event.clientX === 0 && event.clientY === 0;
  const box = event.target.getBoundingClientRect();
  const point = isByKey ? { x: box.left + box.width / 2, y: box.top + box.height / 2 } : { x: event.clientX, y: event.clientY };
  show(entries, point);
}
