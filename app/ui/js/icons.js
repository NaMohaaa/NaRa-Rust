// The pictures of apps, and the letter that stands in for one that has none.

import { letterOf, plateColor } from './colors.js';
import { h, say } from './dom.js';

const tints = new Map();
const TINT_SIDE = 12;

const plate = (name, color) =>
  h('span.plate', { 'aria-hidden': 'true', style: { background: color ?? plateColor(name) } }, letterOf(name));

/** `source` is an address, or nothing for the letter. `side` is in pixels. */
export function picture(name, source, side, color) {
  const element = h('span.picture', { 'aria-hidden': 'true', style: { '--side': `${side}px` } });
  repicture(element, name, source, color);
  return element;
}

/** Only does something if it is another picture than before, so that nothing flickers. */
export function repicture(element, name, source, color) {
  const wanted = `${source ?? ''}|${name}|${color ?? ''}`;
  if (element.dataset.shows === wanted) return;
  element.dataset.shows = wanted;
  if (!source) {
    element.replaceChildren(plate(name, color));
    return;
  }
  const image = new Image();
  image.crossOrigin = 'anonymous';
  image.decoding = 'async';
  image.loading = 'lazy';
  image.draggable = false;
  image.alt = '';
  image.onerror = () => {
    if (element.dataset.shows === wanted) element.replaceChildren(plate(name, color));
  };
  image.src = source;
  const old = element.firstElementChild;
  if (old?.tagName === 'IMG') {
    // The old one stays until the new one is there.
    image.loading = 'eager';
    image.onload = () => element.dataset.shows === wanted && element.replaceChildren(image);
  } else {
    element.replaceChildren(image);
  }
}

export const sourceOf = (app) => `http://icon.localhost/${encodeURIComponent(app.id)}?v=${app.icon}`;

export const appIcon = (app, side) => picture(app.name, sourceOf(app), side);
export const refreshIcon = (element, app) => repicture(element, app.name, sourceOf(app));

/** The colour that a picture is remembered by: the average of its points, where strong colours count more. */
export function mainColor(points) {
  let [red, green, blue, all] = [0, 0, 0, 0];
  for (let at = 0; at < points.length; at += 4) {
    const [r, g, b, alpha] = points.slice(at, at + 4);
    const [high, low] = [Math.max(r, g, b), Math.min(r, g, b)];
    const weight = (alpha / 255) * (high ? (high - low) / high : 0) ** 2 * (high / 255);
    red += r * weight;
    green += g * weight;
    blue += b * weight;
    all += weight;
  }
  // Grey and black ones have none, and then the purple of NaRa does.
  if (all < points.length / 4 / 40) return null;
  return `rgb(${Math.round(red / all)} ${Math.round(green / all)} ${Math.round(blue / all)})`;
}

/** Lets a tile shine in the colour of its picture. Worked out once, when somebody first points at it. */
export function tint(element, holder) {
  const image = holder.querySelector('img');
  if (!image?.complete || !image.naturalWidth) return;
  if (!tints.has(image.src)) {
    let color = null;
    try {
      const canvas = new OffscreenCanvas(TINT_SIDE, TINT_SIDE);
      const brush = canvas.getContext('2d', { willReadFrequently: true });
      brush.drawImage(image, 0, 0, TINT_SIDE, TINT_SIDE);
      color = mainColor(brush.getImageData(0, 0, TINT_SIDE, TINT_SIDE).data);
    } catch {
      // A picture that cannot be read shines like NaRa.
    }
    tints.set(image.src, color);
  }
  const color = tints.get(image.src);
  if (color) element.style.setProperty('--tint', color);
  else element.style.removeProperty('--tint');
}

/** A name with the parts that were searched for. */
export function marked(element, name, parts = []) {
  if (!parts.length) {
    if (element.childElementCount) element.replaceChildren(name);
    else say(element, name);
    return;
  }
  const pieces = [];
  let at = 0;
  for (const [start, length] of parts) {
    if (start > at) pieces.push(name.slice(at, start));
    pieces.push(h('mark', {}, name.slice(start, start + length)));
    at = start + length;
  }
  pieces.push(name.slice(at));
  element.replaceChildren(...pieces);
}
