// Moving through tiles and lists with the keyboard. A whole grid is one stop for Tab, and the arrows move inside.

import { isArabic } from './text.js';

/** Which of the boxes comes next in a direction. Pure, so that it can be tested: boxes are { left, top, width, height }. */
export function next(boxes, at, key, isMirrored = false) {
  if (!boxes.length) return -1;
  if (at < 0) return 0;
  const [forward, back] = isMirrored ? ['ArrowLeft', 'ArrowRight'] : ['ArrowRight', 'ArrowLeft'];
  const last = boxes.length - 1;
  if (key === 'Home') return 0;
  if (key === 'End') return last;
  if (key === forward) return Math.min(last, at + 1);
  if (key === back) return Math.max(0, at - 1);
  const isDown = key === 'ArrowDown' || key === 'PageDown';
  const steps = key.startsWith('Page') ? 5 : 1;
  let now = at;
  for (let step = 0; step < steps; step++) {
    const box = boxes[now];
    const middle = box.left + box.width / 2;
    const isBeyond = (other) => (isDown ? other.top >= box.top + box.height - 1 : other.top + other.height <= box.top + 1);
    const rows = boxes.filter(isBeyond).map((other) => other.top);
    if (!rows.length) break;
    const row = isDown ? Math.min(...rows) : Math.max(...rows);
    let best = -1;
    boxes.forEach((other, index) => {
      if (Math.abs(other.top - row) > 2) return;
      const distance = Math.abs(other.left + other.width / 2 - middle);
      if (best < 0 || distance < Math.abs(boxes[best].left + boxes[best].width / 2 - middle)) best = index;
    });
    now = best;
  }
  return now;
}

const MOVES = ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Home', 'End', 'PageUp', 'PageDown'];

/** Whether it is on the page, as far as the list decides that. */
const isIn = (container) => (element) => {
  const hidden = element.closest('[hidden]');
  return !hidden || hidden === container || !container.contains(hidden);
};

/** Lets the arrows move between everything in `container` that `selector` finds. */
export function walk(container, selector, onMove) {
  const all = () => [...container.querySelectorAll(selector)];
  const single = (element) => {
    all().forEach((other) => (other.tabIndex = other === element ? 0 : -1));
  };
  container.addEventListener('focusin', ({ target }) => {
    const element = target.closest(selector);
    if (element && target === element) single(element);
  });
  container.addEventListener('keydown', (event) => {
    if (!MOVES.includes(event.key) || event.altKey || !event.target.matches(selector)) return;
    const elements = all().filter(isIn(container));
    const at = elements.indexOf(event.target);
    const to = elements[next(elements.map((element) => element.getBoundingClientRect()), at, event.key, isArabic())];
    event.preventDefault();
    event.stopPropagation();
    if (!to || to === event.target) return;
    single(to);
    to.focus({ preventScroll: true });
    to.scrollIntoView({ block: 'nearest' });
    onMove?.(to, event);
  });
}

/** After the list has changed: one of them can be reached with Tab, `first` if none could be. */
export function keepStop(container, selector, first) {
  const elements = [...container.querySelectorAll(selector)].filter(isIn(container));
  if (elements.length && !elements.some((element) => element.tabIndex === 0)) (elements.find((one) => one === first) ?? elements[0]).tabIndex = 0;
}

/** The Latin letter of a key. With an Arabic keyboard the key of F gives another one, and still means Ctrl+F. */
export function latin({ code, key }) {
  const letter = key.toLowerCase();
  return /^[a-z]$/.test(letter) || !/^Key[A-Z]$/.test(code) ? letter : code.slice(3).toLowerCase();
}

/** The names of keys, the way the Rust side reads them. */
const KEY_NAMES = {
  ' ': 'Space', ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right', PageUp: 'PageUp', PageDown: 'PageDown',
  Insert: 'Insert', Delete: 'Delete', Home: 'Home', End: 'End', Tab: 'Tab', Enter: 'Enter', Backspace: 'Backspace',
};

const SIGNS = {
  Backquote: '`', Minus: '-', Equal: '=', BracketLeft: '[', BracketRight: ']', Backslash: '\\', Semicolon: ';', Quote: "'",
  Comma: ',', Period: '.', Slash: '/',
};

/** Which key was pressed, by its place: Alt and Shift would turn a letter into another sign. */
export function keyName({ code, key }) {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit\d$/.test(code)) return code.slice(5);
  if (/^F([1-9]|1\d|2[0-4])$/.test(code)) return code;
  return SIGNS[code] ?? KEY_NAMES[code === 'Space' ? ' ' : key] ?? null;
}
