// Burns the picture of an app to ash, one frame after the other: lit from below it smoulders until `finish`, then it is eaten up along a
// ragged line and leaves a small heap. Every frame follows from its time alone, so skipping some does no harm.

export const WIDTH = 1.5;
export const HEIGHT = 5 / 3;
const LEFT = 0.25;
const TOP = 0.5;
// Seconds: until it burns well, until it is gone, until the ash has settled.
const LIGHTING = 0.8;
const EATING = 1.7;
const SETTLING = 0.9;
// How far the fire has come: before it is lit, while it waits, and when nothing is left.
const UNLIT = -0.32;
const WAITING = 0.12;
const EATEN = 1.06;
const FLAKES = 60;
const SPARKS = 30;

/** The colours of the fire in the picture of NaRa. */
const RAMP = [
  [0, 0, 0, 0], [0.10, 0x10, 0, 0x1F], [0.30, 0x41, 0x08, 0x8A], [0.52, 0x7D, 0x14, 0xEA],
  [0.72, 0xA9, 0x3B, 0xFF], [0.88, 0xCF, 0x7D, 0xFF], [1, 0xF3, 0xD6, 0xFF],
];

const clamp = (value, low, high) => (value < low ? low : value > high ? high : value);
const blend = (a, b, part) => a + (b - a) * part;
const easeOut = (t) => 1 - (1 - clamp(t, 0, 1)) ** 3;

function smooth(from, to, value) {
  const t = clamp((value - from) / (to - from), 0, 1);
  return t * t * (3 - 2 * t);
}

function hash(x, y, seed) {
  let h = (Math.imul(x, 374761393) + Math.imul(y, 668265263) + Math.imul(seed, 974711)) >>> 0;
  h = Math.imul(h ^ (h >>> 13), 1274126177) >>> 0;
  h = Math.imul(h ^ (h >>> 16), 2246822519) >>> 0;
  return ((h ^ (h >>> 15)) & 0xFFFFFF) / 0x1000000;
}

/** Smooth noise from 0 to 1. */
function noise(x, y, seed) {
  const ix = Math.floor(x);
  const iy = Math.floor(y);
  let fx = x - ix;
  let fy = y - iy;
  fx = fx * fx * (3 - 2 * fx);
  fy = fy * fy * (3 - 2 * fy);
  return blend(
    blend(hash(ix, iy, seed), hash(ix + 1, iy, seed), fx),
    blend(hash(ix, iy + 1, seed), hash(ix + 1, iy + 1, seed), fx),
    fy,
  );
}

function glowing(heat) {
  heat = clamp(heat, 0, 1);
  let k = 1;
  while (RAMP[k][0] < heat) k++;
  const [a, b] = [RAMP[k - 1], RAMP[k]];
  const part = (heat - a[0]) / (b[0] - a[0]);
  return [blend(a[1], b[1], part), blend(a[2], b[2], part), blend(a[3], b[3], part)];
}

export class Ash {
  /** `icon`: the points of a square picture, as a canvas gives them. */
  constructor(icon, side) {
    this.icon = icon;
    this.side = side;
    this.width = Math.round(side * WIDTH);
    this.height = Math.round(side * HEIGHT);
    this.end = Infinity;
    const { width, height } = this;
    this.fuse = new Float32Array(side * side);
    this.heat = new Float32Array(width * height);
    this.front = new Float32Array(width);
    this.fuel = new Float32Array(width);
    this.spare = new Float32Array(width);
    this.heap = new Float32Array(width);
    this.foot = new Float32Array(width);
    this.glowWidth = Math.max(2, (width + 3) >> 2);
    this.glowHeight = Math.max(2, (height + 3) >> 2);
    this.glow = new Float32Array(this.glowWidth * this.glowHeight);
    this.glowSpare = new Float32Array(this.glowWidth * this.glowHeight);
    // With premultiplied alpha, as it is painted.
    this.paint = new Float32Array(width * height * 4);

    // Many icons have empty edges. The fire starts where the picture does.
    let [left, right, top, bottom] = [side, 0, side, 0];
    for (let i = 0; i < side * side; i++) {
      if (icon[i * 4 + 3] < 24) continue;
      const [x, y] = [i % side, Math.trunc(i / side)];
      left = Math.min(left, x);
      right = Math.max(right, x);
      top = Math.min(top, y);
      bottom = Math.max(bottom, y);
    }
    if (right < left) [left, right, top, bottom] = [0, side - 1, 0, side - 1];
    const high = bottom - top + 1;
    for (let y = 0; y < side; y++) {
      for (let x = 0; x < side; x++) {
        const [u, v] = [x / side, y / side];
        const ragged = 0.50 * noise(3.2 * u, 3.2 * v, 21) + 0.30 * noise(8 * u, 8 * v, 22) + 0.20 * noise(21 * u, 21 * v, 23);
        this.fuse[y * side + x] = 0.70 * (bottom + 1 - y) / high + 0.30 * clamp(0.5 + (ragged - 0.5) * 1.9, 0, 1);
      }
    }
    this.ground = Math.min(HEIGHT - 0.06, TOP + (bottom + 1) / side + 0.04);
    this.middle = LEFT + (left + right + 1) / 2 / side;
    this.spread = Math.max(0.28, 0.48 * (right - left + 1) / side);
    for (let x = 0; x < width; x++) {
      const across = ((x + 0.5) / side - this.middle) / this.spread;
      const round = Math.max(0, 1 - across * across);
      const bumps = 0.095 + 0.055 * noise(4.5 * x / side, 0.5, 31) + 0.022 * noise(15 * x / side, 0.5, 32) + 0.012 * noise(48 * x / side, 0.5, 33);
      this.heap[x] = round ** 1.3 * bumps;
      this.foot[x] = 0.034 * Math.sqrt(round) + 0.006 * (noise(30 * x / side, 0.5, 34) - 0.5) * round;
    }
  }

  /** Lets the fire have the rest. `now` is in seconds since it was lit. */
  finish(now) {
    this.end = Math.min(this.end, Math.max(now, LIGHTING * 0.6));
  }

  /** Only the ash is left, and nothing moves any more. */
  isOver(now) {
    return now >= this.end + EATING + SETTLING;
  }

  reach(now) {
    if (now <= 0) return UNLIT;
    const lit = UNLIT + (WAITING - UNLIT) * easeOut(now / LIGHTING);
    if (now <= this.end) return lit;
    const part = clamp((now - this.end) / EATING, 0, 1);
    return lit + (EATEN - lit) * (0.55 * part + 0.45 * part * part);
  }

  /** Draws a moment into the points of a canvas. 0 is the icon as it is, Infinity the ash. */
  draw(now, points) {
    if (now === Infinity) {
      this.finish(0);
      now = this.end + EATING + SETTLING;
    }
    const { end, paint } = this;
    const reach = this.reach(now);
    const since = now - end;
    // It flares up as soon as it may have everything.
    const fire = smooth(0, LIGHTING * 0.7, now) * (1 + 0.30 * smooth(0, 0.4, since)) * (1 - smooth(0.72, 1.02, since / EATING));
    const embers = 1 - smooth(EATING * 0.9, EATING + SETTLING, since);
    paint.fill(0);
    this.measure(reach);
    if (fire > 0) {
      this.warm(now, fire);
      this.drawGlow(fire);
    }
    this.drawIcon(reach);
    this.drawHeap(now, smooth(0.10, 1.05, since / (EATING + 0.25)), embers);
    this.drawFlakes(now);
    if (fire > 0) this.drawFlames();
    this.drawSparks(now);
    for (let i = 0; i < paint.length; i += 4) {
      const alpha = paint[i + 3];
      const share = alpha > 0 ? 1 / alpha : 0;
      points[i] = paint[i] * share;
      points[i + 1] = paint[i + 1] * share;
      points[i + 2] = paint[i + 2] * share;
      points[i + 3] = alpha * 255;
    }
  }

  /** For every column where the lowest bit of the icon is, on which the flames stand, and whether enough is left to burn. */
  measure(reach) {
    const { side, front, fuel, width, icon, fuse } = this;
    front.fill(0);
    fuel.fill(0);
    const left = Math.trunc(LEFT * side);
    const top = Math.trunc(TOP * side);
    for (let x = 0; x < side; x++) {
      let count = 0;
      for (let y = side - 1; y >= 0; y--) {
        if (icon[(y * side + x) * 4 + 3] < 24 || fuse[y * side + x] < reach) continue;
        if (count++ === 0) front[left + x] = top + y;
      }
      fuel[left + x] = Math.min(1, count / (0.14 * side));
    }
    // Flames stand on a soft line: each spot also burns with what its neighbours have.
    for (let x = 0; x < width; x++) front[x] *= fuel[x];
    for (let pass = 0; pass < 2; pass++) {
      this.blur(front, Math.trunc(side / 14));
      this.blur(fuel, Math.trunc(side / 14));
    }
    let last = 0;
    for (let x = 0; x < width; x++) front[x] = last = fuel[x] > 0.001 ? front[x] / fuel[x] : last;
    for (let x = width - 1; x >= 0; x--) front[x] = last = fuel[x] > 0.001 || front[x] > 0 ? front[x] : last;
  }

  blur(line, radius) {
    let sum = 0;
    for (let x = -radius; x < line.length; x++) {
      if (x + radius < line.length) sum += line[x + radius];
      if (x - radius - 1 >= 0) sum -= line[x - radius - 1];
      if (x >= 0) this.spare[x] = Math.max(0, sum) / (2 * radius + 1);
    }
    line.set(this.spare);
  }

  warm(now, fire) {
    const { width, height, side, front, fuel, heat } = this;
    const along = (line, x) => {
      const at = clamp(x, 0, width - 1.001);
      const i = Math.trunc(at);
      return blend(line[i], line[i + 1], at - i);
    };
    heat.fill(0);
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        let u = (x + 0.5) / side;
        const v = (y + 0.5) / side;
        // The higher, the more they sway.
        const over = clamp(along(front, x) / side - v, 0, 0.7);
        u += (noise(1.9 * u + 7, 2.1 * v + 1.9 * now, 11) - 0.5) * 0.62 * over + (noise(5.5 * u, 5 * v + 3.4 * now, 13) - 0.5) * 0.20 * over;
        const place = u * side - 0.5;
        const has = along(fuel, place);
        const above = along(front, place) / side - v;
        if (has < 0.02 || above < -0.02) continue;
        // Tongues: side by side some are tall and some are low, and they change places.
        const tongue = 0.55 * noise(5.0 * u, 1.5 * now, 12) + 0.45 * noise(10.5 * u + 0.6 * now, 2.6 * now, 14);
        const tall = (0.16 + 1.15 * tongue ** 1.8) * fire * Math.sqrt(has);
        const h = Math.max(0, above) / Math.max(0.02, tall);
        if (h > 1.1) continue;
        const ny = v + 1.35 * now;
        let n = 0.55 * noise(6.5 * u, 3.4 * ny, 1) + 0.30 * noise(14 * u + 3, 7.5 * ny, 2) + 0.15 * noise(29 * u + 5, 16 * ny, 3);
        n = clamp(0.5 + (n - 0.5) * 1.7, 0, 1);
        const hot = 1.20 - 0.75 * h - (1 - n) * (0.55 + 0.75 * h);
        heat[y * width + x] = clamp(hot * smooth(-0.02, 0.05, above) * smooth(1.1, 0.75, h) * smooth(0.02, 0.5, has), 0, 1);
      }
    }
  }

  put(pixel, r, g, b, alpha) {
    if (alpha <= 0) return;
    const { paint } = this;
    const i = pixel * 4;
    const rest = 1 - alpha;
    paint[i] = r * alpha + paint[i] * rest;
    paint[i + 1] = g * alpha + paint[i + 1] * rest;
    paint[i + 2] = b * alpha + paint[i + 2] * rest;
    paint[i + 3] = alpha + paint[i + 3] * rest;
  }

  drawGlow(fire) {
    const { width, height, side, glow, glowSpare, glowWidth, glowHeight, heat } = this;
    glow.fill(0);
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) glow[(y >> 2) * glowWidth + (x >> 2)] += heat[y * width + x] / 16;
    }
    const spread = (from, to, step, other, length, lines) => {
      for (let line = 0; line < lines; line++) {
        for (let i = 0; i < length; i++) {
          let sum = 0;
          for (let k = Math.max(0, i - 2); k <= Math.min(length - 1, i + 2); k++) sum += from[line * other + k * step];
          to[line * other + i * step] = sum / 5;
        }
      }
    };
    for (let pass = 0; pass < 3; pass++) {
      spread(glow, glowSpare, 1, glowWidth, glowWidth, glowHeight);
      spread(glowSpare, glow, glowWidth, 1, glowHeight, glowWidth);
    }
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        const gx = clamp((x - 1.5) / 4, 0, glowWidth - 1.001);
        const gy = clamp((y - 1.5) / 4, 0, glowHeight - 1.001);
        const [ix, iy] = [Math.trunc(gx), Math.trunc(gy)];
        const at = iy * glowWidth + ix;
        const light = blend(blend(glow[at], glow[at + 1], gx - ix), blend(glow[at + glowWidth], glow[at + glowWidth + 1], gx - ix), gy - iy);
        // It has to be gone before the picture ends, or its edge would show.
        const edge = Math.min(x, width - 1 - x, y, height - 1 - y) / (0.16 * side);
        this.put(y * width + x, 0x86, 0x22, 0xF0, 0.62 * light * fire * smooth(0, 1, edge));
      }
    }
  }

  drawIcon(reach) {
    const { side, icon, fuse, width } = this;
    const left = Math.trunc(LEFT * side);
    const top = Math.trunc(TOP * side);
    for (let y = 0; y < side; y++) {
      for (let x = 0; x < side; x++) {
        const i = y * side + x;
        const alpha = icon[i * 4 + 3] / 255;
        if (alpha === 0) continue;
        const ahead = fuse[i] - reach;
        const there = smooth(-0.010, 0.006, ahead);
        if (there === 0) continue;
        // From the edge inwards: bright, purple, black, and the picture as it was.
        const rim = 1 - smooth(0.006, 0.042, ahead);
        const ember = (1 - smooth(0.02, 0.12, ahead)) * (0.55 + 0.45 * noise(26 * x / side, 26 * y / side, 41));
        const charred = 1 - 0.86 * (1 - smooth(0.05, 0.26, ahead));
        const [r, g, b] = glowing(0.50 + 0.42 * rim);
        const lit = Math.max(rim, 0.75 * ember);
        this.put(
          (top + y) * width + left + x,
          blend(icon[i * 4] * charred, r, lit), blend(icon[i * 4 + 1] * charred, g, lit), blend(icon[i * 4 + 2] * charred, b, lit),
          alpha * there,
        );
      }
    }
  }

  drawFlames() {
    this.heat.forEach((heat, i) => {
      if (heat <= 0.02) return;
      const [r, g, b] = glowing(0.30 + 0.72 * heat);
      this.put(i, r, g, b, 0.90 * smooth(0.02, 0.50, heat));
    });
  }

  drawHeap(now, grown, embers) {
    if (grown <= 0) return;
    const { side, width, height, heap, foot, ground } = this;
    const aside = Math.trunc(side / 14);
    for (let x = 0; x < width; x++) {
      const high = heap[x] * grown - 0.03 * (1 - grown); // small at first, not flat
      if (high < 0.004) continue;
      // It lies on the ground like a heap seen from slightly above, so its foot is round. The light comes from the left.
      const top = ground - high;
      const low = ground + foot[x] * Math.min(1, high * 25);
      const slope = clamp((heap[Math.min(width - 1, x + aside)] - heap[Math.max(0, x - aside)]) * 14, -1, 1);
      for (let y = Math.max(0, Math.trunc(top * side) - 1); y < Math.min(height, low * side + 1); y++) {
        const [u, v] = [(x + 0.5) / side, (y + 0.5) / side];
        const cover = clamp((v - top) * side + 0.5, 0, 1) * clamp((low - v) * side + 0.5, 0, 1);
        if (cover === 0) continue;
        const deep = (v - top) / (low - top);
        // Flakes lie on each other: soft folds, fine grain, and a few light and black bits.
        const grain = 0.55 * (noise(13 * u, 30 * v, 51) - 0.5) + 0.40 * (noise(52 * u, 80 * v, 52) - 0.5);
        const bit = noise(40 * u, 62 * v, 55);
        const grey = clamp(0.66 + 0.15 * slope * (1 - 0.6 * deep) - 0.36 * deep * deep + grain + 0.30 * smooth(0.80, 0.92, bit) - 0.35 * (1 - smooth(0.08, 0.20, bit)), 0, 1.3);
        const spot = smooth(0.54, 0.78, noise(15 * u, 21 * v, 53)) * (0.62 + 0.38 * Math.sin(now * 5 + 9 * noise(6 * u, 6 * v, 54)))
          * embers * smooth(0.05, 0.35, deep) * smooth(1, 0.8, deep);
        const [r, g, b] = glowing(0.55 + 0.45 * spot);
        this.put(y * width + x, blend(58 + 132 * grey, r, spot), blend(54 + 127 * grey, g, spot), blend(66 + 134 * grey, b, spot), cover);
      }
    }
  }

  /** Bits of ash that come loose where the fire is and sink to the heap. */
  drawFlakes(now) {
    const { end, side, width, ground, middle, spread, heap } = this;
    if (now < end) return;
    for (let i = 0; i < FLAKES; i++) {
      const start = end + EATING * (0.04 + 0.90 * (i + hash(i * 37, 1, 61)) / FLAKES);
      const age = now - start;
      if (age < 0) continue;
      const from = TOP + (ground - TOP - 0.05) * (1 - clamp(this.reach(start), 0, 1));
      const x = middle + (hash(i * 37, 2, 61) - 0.5) * 1.7 * spread * (1 - 0.35 * Math.min(1, age)) + 0.035 * Math.sin(age * 6 + i);
      const column = clamp(Math.trunc(x * side), 0, width - 1);
      const y = from + 0.10 * age + 1.1 * age * age;
      if (y > ground - 0.8 * heap[column]) continue;
      const grey = 95 + 85 * hash(i * 37, 3, 61);
      const hot = Math.max(0, 1 - age * 3.2);
      const [r, g, b] = glowing(0.7);
      this.dot(x, y, 0.005 + 0.012 * hash(i * 37, 4, 61) * hash(i * 37, 5, 61), [blend(grey, r, hot), blend(grey - 5, g, hot), blend(grey + 9, b, hot)], 0.9 * smooth(0, 0.08, age));
    }
  }

  drawSparks(now) {
    const { end, ground, middle, spread } = this;
    for (let i = 0; i < SPARKS; i++) {
      // Each rises again and again, every time on another way.
      const life = 0.65 + 0.6 * hash(i, 1, 71);
      const turn = Math.floor(now / life + hash(i, 2, 71));
      const start = (turn - hash(i, 2, 71)) * life;
      const part = (now - start) / life;
      // The last ones are out before the ash has settled.
      if (start < 0.15 || start > end + EATING * 0.75) continue;
      const seed = i + 131 * turn;
      if (hash(seed, 3, 71) > (start < end ? 0.45 : 1)) continue;
      const from = ground - 0.05 - (ground - TOP - 0.05) * clamp(this.reach(start), 0, 1);
      const up = easeOut(part) * (0.28 + 0.42 * hash(seed, 5, 71));
      const x = middle + (hash(seed, 4, 71) - 0.5) * 1.8 * spread + 0.10 * Math.sin(5 * part + 6 * hash(seed, 6, 71)) * part;
      const light = Math.min(1, part * 8) * (1 - part) * (0.75 + 0.25 * Math.sin(now * 40 + i));
      this.dot(x, from - up, 0.005 + 0.012 * hash(seed, 7, 71) * hash(seed, 8, 71), glowing(0.60 + 0.40 * (1 - part)), Math.min(1, 1.5 * light));
    }
  }

  dot(x, y, radius, [r, g, b], alpha) {
    const { side, width, height } = this;
    const [cx, cy, size] = [x * side, y * side, Math.max(0.7, radius * side)];
    for (let py = Math.max(0, Math.trunc(cy - size - 1)); py <= Math.min(height - 1, Math.trunc(cy + size + 1)); py++) {
      for (let px = Math.max(0, Math.trunc(cx - size - 1)); px <= Math.min(width - 1, Math.trunc(cx + size + 1)); px++) {
        this.put(py * width + px, r, g, b, alpha * clamp(size + 0.5 - Math.hypot(px + 0.5 - cx, py + 0.5 - cy), 0, 1));
      }
    }
  }
}
