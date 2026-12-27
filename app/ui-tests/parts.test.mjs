import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import test from 'node:test';
import { Ash } from '../ui/js/ash.js';
import { inkOn, isHex, letterOf, luminance, parse, plateColor, PRESETS, readable, toHex } from '../ui/js/colors.js';
import { Film, levelOf, Mood, NORMAL, Painter } from '../ui/js/fire.js';
import { keyName, latin, next } from '../ui/js/keys.js';
import { ordered } from '../ui/js/order.js';

const contrast = (a, b) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);

test('any colour can be read, in the dark and in the light', () => {
  for (const hex of [...PRESETS.map(([, color]) => color), '#000000', '#FFFFFF', '#0000FF', '#FFFF00', '#A855F7']) {
    assert.ok(contrast(luminance(parse(readable(hex, 0.018, true))), 0.018) >= 4.4, `${hex} in the dark`);
    assert.ok(contrast(luminance(parse(readable(hex, 0.93, false))), 0.93) >= 4.4, `${hex} in the light`);
    assert.ok(contrast(luminance(parse(inkOn(hex))), luminance(parse(hex))) >= 3, `letters on ${hex}`);
  }
  assert.equal(toHex(parse('#a1b2c3')), '#A1B2C3');
  for (const wrong of [null, '', 'red', '#FFF', '#12345G', '#1234567']) assert.equal(isHex(wrong), false);
});

test('an app without a picture has its letter and always the same colour', () => {
  assert.equal(plateColor('Steam'), plateColor('Steam'));
  assert.notEqual(plateColor('Steam'), plateColor('Spotify'));
  assert.deepEqual(['steam', '  7-Zip', '«лес»', 'تطبيق', 'ßeta', '***', ''].map(letterOf), ['S', '7', 'Л', 'ت', 'ß', '?', '?']);
});

test('the arrows go through a grid with a short last row', () => {
  // 3 in a row, 7 in all.
  const boxes = Array.from({ length: 7 }, (_, at) => ({ left: (at % 3) * 100, top: Math.floor(at / 3) * 50, width: 90, height: 48 }));
  const from = (at, key, isMirrored) => next(boxes, at, key, isMirrored);
  assert.equal(from(1, 'ArrowDown'), 4);
  assert.equal(from(5, 'ArrowDown'), 6);
  assert.equal(from(6, 'ArrowDown'), 6);
  assert.equal(from(6, 'ArrowUp'), 3);
  assert.equal(from(0, 'ArrowUp'), 0);
  assert.equal(from(2, 'ArrowRight'), 3);
  assert.equal(from(2, 'ArrowRight', true), 1);
  assert.equal(from(2, 'ArrowLeft', true), 3);
  assert.equal(from(4, 'Home'), 0);
  assert.equal(from(4, 'End'), 6);
  assert.equal(from(1, 'PageDown'), 6);
  assert.equal(from(-1, 'ArrowDown'), 0);
  assert.equal(next([], 0, 'ArrowDown'), -1);
});

test('apps that were dragged go to their new place together', () => {
  const all = ['a', 'b', 'c', 'd', 'e'];
  assert.deepEqual(ordered(all, ['a'], { tile: 'c', isAfter: false }), ['b', 'a', 'c', 'd', 'e']);
  assert.deepEqual(ordered(all, ['a'], { tile: 'c', isAfter: true }), ['b', 'c', 'a', 'd', 'e']);
  assert.deepEqual(ordered(all, ['e', 'b'], { tile: 'a', isAfter: false }), ['e', 'b', 'a', 'c', 'd']);
  // On one of themselves: nothing gets lost.
  for (const isAfter of [true, false]) {
    for (const tile of ['b', 'd']) assert.deepEqual([...ordered(all, ['b', 'd'], { tile, isAfter })].sort(), all);
  }
});

test('the shortcut goes by the place of a key, not by what it types', () => {
  const name = (code, key) => keyName({ code, key });
  assert.equal(name('KeyN', 'ń'), 'N');
  assert.equal(name('Digit4', '$'), '4');
  assert.equal(name('Space', ' '), 'Space');
  assert.equal(name('ArrowUp', 'ArrowUp'), 'Up');
  assert.equal(name('Backquote', '`'), '`');
  assert.equal(name('F12', 'F12'), 'F12');
  assert.equal(name('ControlLeft', 'Control'), null);
  assert.equal(name('MediaPlayPause', 'MediaPlayPause'), null);
});

const film = await Film.read(new Uint8Array(readFileSync(join(import.meta.dirname, '../ui/nara.fire'))));

test('Ctrl+F works with an Arabic keyboard, and where the letters are at other places', () => {
  assert.equal(latin({ code: 'KeyF', key: 'ب' }), 'f');
  assert.equal(latin({ code: 'KeyF', key: 'F' }), 'f');
  assert.equal(latin({ code: 'KeyY', key: 'f' }), 'f');
  assert.equal(latin({ code: 'Comma', key: 'و' }), 'و');
});

test('the fire burns, higher when it is wild, and does not repeat a picture', () => {
  const painter = new Painter(film, 64, false);
  const bright = (strength) => {
    painter.paint(0.3, strength);
    return painter.pixels.reduce((sum, part, at) => (at % 4 === 3 ? sum + part : sum), 0);
  };
  const [calm, normal, wild] = [bright(0), bright(NORMAL), bright(1)];
  assert.ok(calm > 0 && calm < normal && normal < wild, `${calm} ${normal} ${wild}`);
  assert.equal(painter.paint(0.3, 1), false);
  assert.equal(painter.paint(0.6, 1), true);
  // On the plate nothing shines through but the round corners.
  const plate = new Painter(film, 64, true);
  plate.paint(0, NORMAL);
  assert.equal(plate.pixels[3], 0);
  assert.equal(plate.pixels[(32 * 64 + 32) * 4 + 3], 255);
});

test('the fire follows the load slowly and never leaves its bounds', () => {
  const mood = new Mood();
  mood.feel(1);
  mood.step(0.25);
  assert.ok(mood.strength > NORMAL && mood.strength < 0.75);
  for (let i = 0; i < 200; i++) mood.step(5);
  assert.ok(mood.strength > 0.99 && mood.strength <= 1);
  mood.feel(0);
  for (let i = 0; i < 400; i++) mood.step(0.25);
  assert.ok(mood.strength >= 0 && mood.strength < 0.01);
  assert.ok(mood.moment >= 0 && mood.moment < 1);
});

test('what the fire says does not flicker at the border', () => {
  assert.deepEqual([0, 0.17, 0.18, 0.54, 0.55, 1].map((load) => levelOf(load, 0)), [0, 0, 1, 1, 2, 2]);
  assert.equal(levelOf(0.52, 2), 2);
  assert.equal(levelOf(0.49, 2), 1);
  assert.equal(levelOf(0.14, 1), 1);
  assert.equal(levelOf(0.12, 1), 0);
});

test('an icon burns down to ash', () => {
  const side = 48;
  const icon = new Uint8ClampedArray(side * side * 4).fill(255);
  const ash = new Ash(icon, side);
  const points = new Uint8ClampedArray(ash.width * ash.height * 4);
  const middle = () => {
    // How much of the picture is left in its upper half.
    let sum = 0;
    for (let y = Math.round(side * 0.55); y < side; y++) sum += points[(y * ash.width + (ash.width >> 1)) * 4 + 3];
    return sum;
  };
  ash.draw(0, points);
  const whole = middle();
  assert.ok(whole > 0);
  assert.equal(ash.isOver(1000), false, 'it waits for the work, however long that takes');
  ash.finish(2);
  assert.equal(ash.isOver(2.1), false);
  assert.equal(ash.isOver(10), true);
  ash.draw(10, points);
  assert.ok(middle() < whole / 10, 'nothing of the picture is left');
  const ground = points.subarray(Math.round(side * 1.4) * ash.width * 4);
  assert.ok(ground.some((part, at) => at % 4 === 3 && part > 100), 'and its ash lies there');
});
