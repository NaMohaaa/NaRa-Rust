// Dragging apps with the pointer: onto the sidebar, onto a collection, or to another place on the page.

import { h } from './dom.js';
import { app } from './state.js';
import { appIcon } from './icons.js';
import { ordered } from './order.js';
import { isArabic, N } from './text.js';

/** So far the pointer has to go before it is no click any more. */
const START = 6;
const EDGE = 48;

let drag = null;
/** Right after a drag the browser also reports a click. */
let hasJustDragged = false;

export const wasDragged = () => hasJustDragged;

/**
 * Whatever takes apps says so: element.drop = { words, take(ids) }.
 */
const targetAt = (x, y) => {
  let element = document.elementFromPoint(x, y);
  while (element && !element.drop) element = element.parentElement;
  return element;
};

function ghost(ids) {
  const first = app(ids[0]);
  return h('div.ghost', { 'aria-hidden': 'true' },
    h('span.stack', {}, ids.slice(0, 3).map((id) => app(id) && appIcon(app(id), 32))),
    h('span.words', { dir: 'auto' }, ids.length === 1 ? first?.name ?? '' : N(ids.length, '{0} app', '{0} apps')));
}

/** Where between the tiles the apps would land. */
function spot(list, x, y) {
  const tiles = [...list.querySelectorAll('[data-id]')];
  let best = null;
  for (const tile of tiles) {
    const box = tile.getBoundingClientRect();
    if (y < box.top - 8 || y > box.bottom + 8) continue;
    const middle = box.left + box.width / 2;
    const distance = Math.abs(x - middle);
    if (!best || distance < best.distance) best = { tile, distance, isAfter: isArabic() ? x < middle : x > middle };
  }
  // In a list of rows it goes by height.
  if (best && list.dataset.layout === 'list') {
    const row = tiles.map((tile) => [tile, tile.getBoundingClientRect()]).find(([, box]) => y >= box.top && y <= box.bottom);
    if (row) best = { tile: row[0], isAfter: y > row[1].top + row[1].height / 2 };
  }
  return best;
}

function mark(at) {
  document.querySelectorAll('.before, .after').forEach((tile) => tile.classList.remove('before', 'after'));
  at?.tile.classList.add(at.isAfter ? 'after' : 'before');
}

function begin() {
  drag.hasBegun = true;
  drag.ids = drag.idsOf();
  drag.ghost = ghost(drag.ids);
  document.body.append(drag.ghost);
  document.body.classList.add('dragging');
  drag.source.setPointerCapture?.(drag.pointer);
}

function move(event) {
  if (!drag || event.pointerId !== drag.pointer) return;
  const { clientX: x, clientY: y } = event;
  if (!drag.hasBegun) {
    if (Math.hypot(x - drag.x, y - drag.y) < START) return;
    begin();
  }
  drag.ghost.style.transform = `translate(${x + (isArabic() ? -12 : 12)}px, ${y + 10}px)`;
  const target = targetAt(x, y);
  if (target !== drag.target) {
    drag.target?.classList.remove('taking');
    drag.target = target;
    target?.classList.add('taking');
  }
  const { list } = drag;
  drag.spot = !target && list?.contains(document.elementFromPoint(x, y)) ? spot(list, x, y) : null;
  mark(drag.spot);
  const box = drag.scroller?.getBoundingClientRect();
  drag.speed = !box || x < box.left || x > box.right ? 0 : y < box.top + EDGE ? -12 : y > box.bottom - EDGE ? 12 : 0;
  if (drag.speed && !drag.scrolling) scroll();
}

function scroll() {
  drag.scrolling = requestAnimationFrame(() => {
    if (!drag?.speed) {
      if (drag) drag.scrolling = 0;
      return;
    }
    drag.scroller.scrollTop += drag.speed;
    scroll();
  });
}

/** The click that belongs to a drag comes right after the button is let go. */
function waitForClick(isHeld) {
  hasJustDragged = true;
  const names = ['pointerup', 'pointercancel', 'pointerdown'];
  const over = (event) => {
    names.forEach((name) => removeEventListener(name, over, true));
    if (event?.type === 'pointerdown') hasJustDragged = false;
    else setTimeout(() => (hasJustDragged = false));
  };
  if (isHeld) names.forEach((name) => addEventListener(name, over, true));
  else over();
}

function end(isDropped, isHeld = false) {
  removeEventListener('pointermove', move);
  removeEventListener('pointerup', drop);
  removeEventListener('pointercancel', cancel);
  removeEventListener('keydown', escape, true);
  const one = drag;
  drag = null;
  if (!one?.hasBegun) return;
  waitForClick(isHeld);
  one.ghost.remove();
  one.target?.classList.remove('taking');
  document.body.classList.remove('dragging');
  mark(null);
  if (!isDropped) return;
  if (one.target) one.target.drop.take(one.ids);
  else if (one.spot) one.onOrder?.(ordered([...one.list.querySelectorAll('[data-id]')].map((tile) => tile.dataset.id), one.ids, one.spot));
}

const drop = () => end(true);
const cancel = () => end(false);
function escape(event) {
  if (event.key !== 'Escape' || !drag?.hasBegun) return;
  event.preventDefault();
  event.stopPropagation();
  end(false, true);
}

/**
 * Call it when the main button goes down on a tile. `idsOf` says which apps come along, `list` is where they can get another order
 * and `onOrder` hears of it.
 */
export function mayDrag(event, { source, idsOf, list, onOrder, scroller }) {
  if (event.button !== 0 || event.pointerType === 'touch') return;
  drag = { x: event.clientX, y: event.clientY, pointer: event.pointerId, source, idsOf, list, onOrder, scroller };
  addEventListener('pointermove', move);
  addEventListener('pointerup', drop);
  addEventListener('pointercancel', cancel);
  addEventListener('keydown', escape, true);
}
