// The words of the pages. English is what stands in the code; Arabic comes from the same table that the Rust side uses.

const ISOLATE = '\u2068';
const END_ISOLATE = '\u2069';
const LEFT_TO_RIGHT = '\u200E';
const RIGHT_TO_LEFT = '\u200F';

let table = null;

/** `null` for English. */
export function setTexts(texts) {
  table = texts;
}

export const isArabic = () => table !== null;

/** Puts the values in the place of {0}, {1} and so on, in one go: a value may hold braces itself. */
function fill(text, values, dress) {
  return text.replace(/\{(\d+)\}/g, (whole, at) => {
    const value = values[at];
    if (value === undefined || value === null) return whole;
    return typeof value === 'number' ? String(value) : dress(String(value));
  });
}

/** A name in other letters keeps its own direction inside of an Arabic sentence. */
function isolated(name) {
  const letter = name.match(/\p{L}/u)?.[0];
  const edge = letter && !/[\u0590-\u08FF]/.test(letter) ? LEFT_TO_RIGHT : '';
  return ISOLATE + edge + name + edge + END_ISOLATE;
}

function fillArabic(text, values) {
  const filled = fill(text, values, isolated);
  return /^[\u20680-9]/.test(filled) ? RIGHT_TO_LEFT + filled : filled;
}

/** A text of the interface. */
export function T(english, ...values) {
  if (!table) return fill(english, values, (name) => name);
  return fillArabic(table.texts[english] ?? english, values);
}

/** Which of the five Arabic forms goes with a number. */
export function plural(count) {
  if (count === 1) return 0;
  if (count === 2) return 1;
  const rest = Math.abs(count) % 100;
  if (rest >= 3 && rest <= 10) return 2;
  return rest >= 11 ? 3 : 4;
}

/** A text with a number: {0} is the number, then come the values. */
export function N(count, one, many, ...values) {
  const all = [count, ...values];
  if (!table) return fill(count === 1 ? one : many, all, (name) => name);
  return fillArabic(table.counts[many]?.[plural(count)] ?? many, all);
}
