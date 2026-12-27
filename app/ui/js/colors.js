// The colours the user can choose from, and how a chosen one stays readable.

/** The order matters: new collections take the next one. */
/** The colour of the fire, and of NaRa when it is new. */
export const FIRE = ['Fire purple', '#A855F7'];

export const PRESETS = [
  ['Blue', '#5B8CFF'], ['Cyan', '#22B8DB'], ['Mint', '#2FBF93'], ['Lime', '#8DB83A'], ['Amber', '#E9A23B'],
  ['Coral', '#F2705C'], ['Rose', '#E86AA6'], ['Violet', '#9A7BF5'], ['Graphite', '#8D97A8'],
];

export const parse = (hex) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));
export const toHex = (rgb) => '#' + rgb.map((part) => Math.round(part).toString(16).padStart(2, '0')).join('').toUpperCase();
export const isHex = (text) => /^#[0-9a-f]{6}$/i.test(text ?? '');

export const mix = (from, to, share) => from.map((part, at) => Math.trunc(part + (to[at] - part) * share));

export function luminance(rgb) {
  const [r, g, b] = rgb.map((part) => {
    const c = part / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** Makes a colour lighter on dark and darker on light, until it can be read there. */
export function readable(hex, behind, isDark) {
  let color = parse(hex);
  const towards = isDark ? [255, 255, 255] : [0, 0, 0];
  for (let step = 0; step < 12; step++) {
    const own = luminance(color);
    const contrast = (Math.max(own, behind) + 0.05) / (Math.min(own, behind) + 0.05);
    if (contrast >= 4.5) break;
    color = mix(color, towards, 0.12);
  }
  return toHex(color);
}

/** White letters as long as they have a contrast of 3 on it, otherwise dark ones. */
export const inkOn = (hex) => (luminance(parse(hex)) > 0.3 ? '#160A24' : '#FFFFFF');

/** The plate of an app without a picture: the same colour for the same name, everywhere. */
export function plateColor(name) {
  let hash = 2166136261;
  for (let at = 0; at < name.length; at++) {
    hash = Math.imul(hash ^ name.charCodeAt(at), 16777619) >>> 0;
  }
  return `hsl(${hash % 360} 42% 46%)`;
}

export function letterOf(name) {
  const letter = name.match(/[\p{L}\p{Nd}]/u)?.[0] ?? '?';
  const upper = letter.toUpperCase();
  return upper.length === letter.length ? upper : letter;
}
