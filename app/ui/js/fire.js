// The fire of NaRa. A film holds how hot every point is, for a loop of frames in several strengths. Heat instead of pictures: it stays
// sharp when it is enlarged before it gets its colours, and two strengths can be mixed.

import { T } from './text.js';

const VERSION = 1;
const COLORS = 256;
/** The strength at which the fire looks as in the icon. 0 is calm, 1 is wild. */
export const NORMAL = 0.5;

const ONE = 256;
const CORNER = 0.23;
const GROUND = 0.12;
const CALM_HEIGHT = 0.66;
const CALM_WIDTH = 0.86;

const clamp = (value, low, high) => Math.min(high, Math.max(low, value));

export class Film {
  constructor(strengths, frames, side, ramp, heat) {
    Object.assign(this, { strengths, frames, side, ramp, heat });
  }

  static async read(bytes) {
    const [version, strengths, frames, side] = bytes;
    if (version !== VERSION) throw new Error('Not a film of fire');
    if (!strengths || strengths > 8 || !frames || frames > 120 || side < 4) throw new Error('A film of impossible size');
    const packed = new Blob([bytes.subarray(4)]).stream().pipeThrough(new DecompressionStream('deflate'));
    const all = new Uint8Array(await new Response(packed).arrayBuffer());
    const size = strengths * frames * side * side;
    if (all.length < COLORS * 3 + size) throw new Error('The film ends too early');
    const heat = all.slice(COLORS * 3, COLORS * 3 + size);
    // Stored as differences to the mean of the neighbours left and above.
    for (let frame = 0; frame < size; frame += side * side) {
      for (let at = 0; at < side * side; at++) {
        const left = at % side > 0 ? heat[frame + at - 1] : 0;
        const above = at >= side ? heat[frame + at - side] : 0;
        heat[frame + at] += (left + above) >> 1;
      }
    }
    return new Film(strengths, frames, side, all.slice(0, COLORS * 3), heat);
  }

  /** For flames so small that they would skip points of the large one, which flickers. */
  halved() {
    if (this.half) return this.half;
    const side = this.side >> 1;
    const heat = new Uint8Array(this.strengths * this.frames * side * side);
    let to = 0;
    for (let frame = 0; frame < this.strengths * this.frames; frame++) {
      const from = frame * this.side * this.side;
      for (let y = 0; y < side; y++) {
        for (let x = 0; x < side; x++) {
          const at = from + 2 * (y * this.side + x);
          const { heat: h, side: s } = this;
          heat[to++] = (h[at] + h[at + 1] + h[at + s] + h[at + s + 1] + 2) >> 2;
        }
      }
    }
    return (this.half = new Film(this.strengths, this.frames, side, this.ramp, heat));
  }
}

/** Paints the fire in one size, as points for a canvas. */
export class Painter {
  /** `plate`: on a black plate with round corners, as in the icon. Otherwise what is behind shines through. */
  constructor(film, side, plate) {
    this.film = film.side >= side * 2 ? film.halved() : film;
    this.side = side;
    this.plate = plate;
    this.pixels = new Uint8ClampedArray(side * side * 4);
    this.words = new Uint32Array(this.pixels.buffer);
    this.line = new Int32Array(this.film.side);
    this.columns = [new Int32Array(side), new Int32Array(side)];
    this.rows = [new Int32Array(side), new Int32Array(side)];
    this.colors = new Uint32Array(COLORS);
    for (let i = 0; i < COLORS; i++) {
      const [r, g, b] = film.ramp.subarray(i * 3, i * 3 + 3);
      const alpha = plate ? 255 : Math.max(r, g, b);
      // Fire has no black. As opaque as it is bright, it looks on black exactly as on the plate. A canvas wants the colour undimmed.
      const full = (part) => (alpha ? Math.min(255, Math.round((part * 255) / alpha)) : 0);
      this.colors[i] = ((alpha << 24) | (full(b) << 16) | (full(g) << 8) | full(r)) >>> 0;
    }
    this.calm = -1;
    this.lastFrame = -1;
    this.lastStrength = 0;
  }

  /** False if it would be the picture that was painted last. A calm fire is so slow that this is often the case. */
  paint(moment, strength) {
    strength = clamp(strength, 0, 1);
    const { film, side, words, colors, line } = this;
    const frame = Math.trunc((moment - Math.floor(moment)) * film.frames) % film.frames;
    if (frame === this.lastFrame && Math.abs(strength - this.lastStrength) < 0.01) return false;
    this.lastFrame = frame;
    this.lastStrength = strength;

    // Below normal the same flames are squeezed together. Above, they are mixed with those of a wild fire.
    this.squeeze(Math.max(0, 1 - strength / NORMAL));
    const wildness = Math.round((Math.max(0, strength - NORMAL) / (1 - NORMAL)) * ONE);
    const width = film.side;
    const size = width * width;
    const normal = frame * size;
    const wild = ((film.strengths - 1) * film.frames + frame) * size;
    const { heat } = film;
    const [columns, columnParts] = this.columns;
    const [rows, rowParts] = this.rows;
    for (let y = 0; y < side; y++) {
      const to = y * side;
      if (rows[y] < 0) {
        words.fill(colors[0], to, to + side);
        continue;
      }
      const part = rowParts[y];
      const above = rows[y] * width;
      const below = above + width;
      for (let x = 0; x < width; x++) {
        const upper = heat[normal + above + x] * (ONE - wildness) + heat[wild + above + x] * wildness;
        const lower = heat[normal + below + x] * (ONE - wildness) + heat[wild + below + x] * wildness;
        line[x] = (upper * (ONE - part) + lower * part) >> 8;
      }
      for (let x = 0; x < side; x++) {
        const from = columns[x];
        const share = columnParts[x];
        words[to + x] = from < 0 ? colors[0] : colors[(line[from] * (ONE - share) + line[from + 1] * share) >> 16];
      }
    }
    if (this.plate) this.cutCorners();
    return true;
  }

  squeeze(calm) {
    if (calm === this.calm) return;
    this.calm = calm;
    const height = 1 - calm * (1 - CALM_HEIGHT);
    const width = 1 - calm * (1 - CALM_WIDTH);
    const wide = this.film.side;
    const find = ([from, part], i, at) => {
      if (at < 0 || at > 1) {
        from[i] = -1;
        return;
      }
      const place = clamp(at * wide - 0.5, 0, wide - 1);
      from[i] = Math.min(Math.trunc(place), wide - 2);
      part[i] = Math.round((place - from[i]) * ONE);
    };
    for (let i = 0; i < this.side; i++) {
      const at = (i + 0.5) / this.side;
      find(this.columns, i, 0.5 + (at - 0.5) / width);
      find(this.rows, i, 1 - GROUND + (at - 1 + GROUND) / height);
    }
  }

  cutCorners() {
    const { side, pixels } = this;
    const radius = side * CORNER;
    for (let y = 0; y < radius - 0.5; y++) {
      for (let x = 0; x < radius - 0.5; x++) {
        const cover = clamp(radius - Math.hypot(radius - x - 0.5, radius - y - 0.5) + 0.5, 0, 1);
        if (cover >= 1) break;
        const right = side - 1 - x;
        const bottom = side - 1 - y;
        for (const at of [y * side + x, y * side + right, bottom * side + x, bottom * side + right]) {
          pixels[at * 4 + 3] = 255 * cover;
        }
      }
    }
  }
}

/** Turns how hard the PC works into a fire that flares up quickly, calms down slowly and does not twitch at every change. */
export class Mood {
  strength = NORMAL;
  moment = 0;
  aim = NORMAL;

  /** The fire takes its strength from this load, from 0 to 1, until it hears of another one. */
  feel(load) {
    const aim = clamp((load - 0.05) / (0.8 - 0.05), 0, 1);
    if (aim === 0 || aim === 1 || Math.abs(aim - this.aim) >= 0.06) this.aim = aim;
  }

  relax() {
    this.aim = NORMAL;
  }

  step(seconds) {
    // After a pause the fire goes on where it was instead of jumping.
    const time = clamp(seconds, 0, 0.25);
    const pace = this.aim > this.strength ? 2 : 8;
    this.strength += (this.aim - this.strength) * (1 - Math.exp((-3 * time) / pace));
    const { strength } = this;
    const loop = strength < NORMAL
      ? 3.2 + (2.4 - 3.2) * (strength / NORMAL)
      : 2.4 + (1.7 - 2.4) * ((strength - NORMAL) / (1 - NORMAL));
    this.moment = (this.moment + time / loop) % 1;
  }
}

// ---- On the page -------------------------------------------------------------------------------

const STEP = 50;
const mood = new Mood();
const flames = new Set();
const glows = new Set();
let film = null;
let timer = 0;
let last = 0;
let lastShine = '';
let isVisible = true;
let isLively = true;

const theFilm = () => (film ??= fetch('nara.fire').then((file) => file.arrayBuffer()).then((bytes) => Film.read(new Uint8Array(bytes))));

/**
 * One or several fires in a canvas. `fires` says where each of them is, in shares of its height: { at, size, ahead }.
 */
class Flame {
  constructor(canvas, plate, fires) {
    Object.assign(this, { canvas, plate, fires, painters: null });
    this.watcher = new ResizeObserver(() => this.fit());
    this.watcher.observe(canvas);
  }

  async fit() {
    const { canvas } = this;
    const height = Math.round(canvas.clientHeight * devicePixelRatio);
    const width = Math.round(canvas.clientWidth * devicePixelRatio);
    if (!height || !width || (canvas.height === height && canvas.width === width && this.painters)) return;
    try {
      const read = await theFilm();
      [canvas.width, canvas.height] = [width, height];
      this.painters = this.fires.map(({ at, size, ahead }) => {
        const painter = new Painter(read, Math.max(8, Math.round(height * size)), this.plate);
        const own = new OffscreenCanvas(painter.side, painter.side);
        const picture = new ImageData(painter.pixels, painter.side, painter.side);
        return { painter, own, brush: own.getContext('2d'), picture, at, ahead };
      });
      this.show();
      keepTime();
    } catch (error) {
      console.warn('The fire could not be read', error);
    }
  }

  show() {
    if (!this.painters) return;
    const { canvas } = this;
    let isNew = false;
    for (const one of this.painters) {
      if (one.painter.paint(mood.moment + one.ahead, isLively ? mood.strength : NORMAL)) {
        one.brush.putImageData(one.picture, 0, 0);
        isNew = true;
      }
    }
    if (!isNew) return;
    const brush = canvas.getContext('2d');
    brush.clearRect(0, 0, canvas.width, canvas.height);
    brush.globalCompositeOperation = this.painters.length > 1 ? 'lighter' : 'source-over';
    for (const { own, at } of this.painters) {
      // They stand on the same ground, whatever their size.
      brush.drawImage(own, at * canvas.width - own.width / 2, canvas.height - own.height);
    }
  }
}

function step() {
  const now = performance.now();
  mood.step((now - last) / 1000);
  last = now;
  const shine = (0.35 + 0.65 * mood.strength).toFixed(2);
  if (shine !== lastShine) {
    lastShine = shine;
    glows.forEach((glow) => (glow.style.opacity = shine));
  }
  for (const flame of flames) if (flame.canvas.isConnected) flame.show();
}

function keepTime() {
  const isWanted = isVisible && isLively && flames.size > 0;
  if (isWanted === timer > 0) return;
  clearInterval(timer);
  timer = 0;
  if (isWanted) {
    last = performance.now();
    timer = setInterval(step, STEP);
  }
}

export function light(canvas, { plate = true, fires = [{ at: 0.5, size: 1, ahead: 0 }] } = {}) {
  canvas.setAttribute('aria-hidden', 'true');
  flames.add(new Flame(canvas, plate, fires));
  return canvas;
}

/** An element that shines as strongly as the fire burns. */
export function shine(element) {
  glows.add(element);
  element.style.opacity = lastShine || '0.68';
  return element;
}

/** While nobody can see it, it stands still and costs nothing. */
export function setVisible(visible) {
  isVisible = visible;
  keepTime();
}

export function setLively(lively) {
  isLively = lively;
  flames.forEach((flame) => flame.show());
  keepTime();
}

// From which load on the PC is said to be busy, and to work hard. Less to go back, so that the words do not flicker.
const LEVELS = [0.18, 0.55];
const MARGIN = 0.05;
let level = null;

/** From 0 to 1, or `null` when the fire is to burn as usual. */
export function feel(load) {
  if (load === null) {
    mood.relax();
    level = null;
    return;
  }
  mood.feel(load);
  level = levelOf(load, level ?? 0);
}

export function levelOf(load, before) {
  return LEVELS.filter((from, at) => load >= from - (before > at ? MARGIN : 0)).length;
}

/** What the fire on Home is telling, in words. `null` when it does not follow the PC. */
export function pcMood() {
  if (level === null || !isLively) return null;
  return [T('Your PC is at rest'), T('Your PC is busy'), T('Your PC is working hard')][level];
}
