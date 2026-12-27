// Choosing a colour and a sign, for collections, categories, packs and names.

import { isHex, PRESETS } from './colors.js';
import { glyph, h } from './dom.js';
import { open } from './dialogs.js';
import { T } from './text.js';

export const GLYPHS = [
  ['Folder', '\uE8B7'], ['Star', '\uE734'], ['Game', '\uE7FC'], ['Code', '\uE943'], ['Creative', '\uE790'], ['Music', '\uE8D6'],
  ['Video', '\uE714'], ['Message', '\uE8BD'], ['Globe', '\uE774'], ['Document', '\uE8A5'], ['Work', '\uE821'], ['Education', '\uE7BE'],
  ['Repair', '\uE90F'], ['Lightning', '\uE945'], ['Home', '\uE80F'], ['Heart', '\uEB51'], ['Cloud', '\uE753'], ['Shop', '\uE719'],
];

let count = 0;

/** A row to choose one from. The chosen value is in `.value`. */
function choices(label, all, value, draw, onChange) {
  const name = `choice-${++count}`;
  const group = h('fieldset.choices', {}, h('legend', {}, label));
  const row = h('div.row');
  all.forEach(([words, one]) => {
    const input = h('input', {
      type: 'radio', name, checked: one === value, 'aria-label': words,
      onchange: () => {
        group.value = one;
        onChange?.(one);
      },
    });
    row.append(h('label', { title: words }, input, draw(one)));
  });
  group.append(row);
  group.value = value;
  return group;
}

/** What somebody else has chosen, or an earlier version, stays possible. */
function withOwn(all, value, words) {
  const isKnown = !value || all.some(([, one]) => one.toLowerCase() === value.toLowerCase());
  return isKnown ? all : [[words, value], ...all];
}

export function colorChoice(value, onChange) {
  const all = withOwn(PRESETS.map(([name, hex]) => [T(name), hex]), value, T('Current color'));
  const chosen = all.find(([, hex]) => hex.toLowerCase() === value?.toLowerCase())?.[1];
  return choices(T('Color'), all, chosen, (hex) => h('span.swatch', { style: { background: hex } }), onChange);
}

export function glyphChoice(value, onChange) {
  const all = withOwn(GLYPHS.map(([name, sign]) => [T(name), sign]), value, T('Current icon'));
  return choices(T('Icon'), all, value, (sign) => glyph(sign, '.pick'), onChange);
}

/** Any colour at all. Resolves to #RRGGBB, or `null`. */
export async function customColor(title, start) {
  const picker = h('input.rainbow', { type: 'color', value: isHex(start) ? start.toLowerCase() : '#a855f7' });
  const text = h('input.box', { type: 'text', dir: 'ltr', maxLength: 7, value: picker.value.toUpperCase(), 'aria-label': title });
  picker.addEventListener('input', () => {
    text.value = picker.value.toUpperCase();
    dialog?.setOff(false);
  });
  text.addEventListener('input', () => {
    dialog?.setOff(!isHex(text.value));
    if (isHex(text.value)) picker.value = text.value.toLowerCase();
  });
  picker.setAttribute('aria-label', title);
  const dialog = open({
    title, width: 340, body: h('div.mixing', {}, picker, text), confirm: T('Use this color'), cancel: T('Cancel'), focus: text,
  });
  return (await dialog?.done) ? text.value.toUpperCase() : null;
}
