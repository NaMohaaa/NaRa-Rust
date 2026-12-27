// The colours of the window: those of the theme, and the ones the user has chosen.

import { inkOn, isHex, readable } from './colors.js';
import { setLively } from './fire.js';
import { state, tell } from './state.js';

const prefersLight = matchMedia('(prefers-color-scheme: light)');
const isCalm = matchMedia('(prefers-reduced-motion: reduce)');
const hasOwnColors = matchMedia('(forced-colors: active)');

/** How bright it is behind the words: on dark panels, on light ones, and on the light sidebar. */
const DARK = 0.018;
const LIGHT = 0.93;
const LIGHT_SIDE = 0.7;

export function dress() {
  const { settings, shown } = state;
  const root = document.documentElement;
  const isDark = settings.theme === 'Dark' || (settings.theme === 'System' && !prefersLight.matches);
  root.dataset.theme = isDark ? 'dark' : 'light';
  // Without Mica the window has nothing behind it, so the page paints all of it.
  root.dataset.backdrop = settings.backdrop === 'Mica' && !shown.hasMica ? 'solid' : settings.backdrop?.toLowerCase();
  const isLively = settings.animations && !isCalm.matches;
  root.toggleAttribute('data-calm', !isLively);
  setLively(isLively);

  const paint = (name, value) => (value && !hasOwnColors.matches ? root.style.setProperty(name, value) : root.style.removeProperty(name));
  const windows = isHex(shown.windowsAccent) ? shown.windowsAccent : '#0078D4';
  const accent = isHex(settings.accent) ? settings.accent : windows;
  paint('--accent', accent);
  paint('--on-accent', inkOn(accent));
  paint('--accent-text', readable(accent, isDark ? DARK : LIGHT, isDark));
  paint('--heading', isHex(settings.headingColor) ? readable(settings.headingColor, isDark ? DARK : LIGHT, isDark) : null);
  paint('--side-ink', isHex(settings.sidebarColor) ? readable(settings.sidebarColor, isDark ? DARK : LIGHT_SIDE, isDark) : null);
  names(isDark);
  tell('theme');
}

/** One variable for each colour of a name, so that a change of the theme repaints all of them at once. */
export function names(isDark = document.documentElement.dataset.theme !== 'light') {
  const root = document.documentElement;
  for (const { color } of state.library.apps) {
    if (isHex(color)) root.style.setProperty(`--name-${color.slice(1).toLowerCase()}`, hasOwnColors.matches ? 'CanvasText' : readable(color, isDark ? DARK : LIGHT, isDark));
  }
}

for (const query of [prefersLight, isCalm, hasOwnColors]) query.addEventListener('change', dress);
