// Small helpers to build and change what is on the page.

function add(element, child) {
  if (child === null || child === undefined || child === false) return;
  if (Array.isArray(child)) child.forEach((one) => add(element, one));
  else element.append(child);
}

/**
 * Makes an element: h('button.quiet', { title: 'Hi', onclick }, 'Text', other).
 * Styles go through the object model, because the security rules of the pages forbid them as text.
 */
export function h(what, values, ...children) {
  const [tag, ...classes] = what.split('.');
  const element = document.createElement(tag || 'div');
  if (classes.length) element.className = classes.join(' ');
  if (tag === 'button') element.type = 'button';
  for (const [name, value] of Object.entries(values ?? {})) set(element, name, value);
  children.forEach((child) => add(element, child));
  return element;
}

export function set(element, name, value) {
  if (name === 'style') {
    for (const [property, to] of Object.entries(value)) {
      if (to === null || to === undefined) element.style.removeProperty(property);
      else element.style.setProperty(property, to);
    }
  } else if (name === 'class') {
    value.split(' ').filter(Boolean).forEach((one) => element.classList.add(one));
  } else if (name === 'data') {
    Object.assign(element.dataset, value);
  } else if (name.startsWith('on')) {
    element.addEventListener(name.slice(2), value);
  } else if (name.includes('-') || name === 'role') {
    if (value === null || value === undefined || value === false) element.removeAttribute(name);
    else element.setAttribute(name, value === true ? 'true' : value);
  } else if (value !== undefined && value !== null) {
    element[name] = value;
  }
}

/** A sign from the symbol font of Windows. Screen readers skip it, the words beside it say the same. */
export const glyph = (sign, extra = '') => h(`span.glyph${extra}`, { 'aria-hidden': 'true' }, sign);

export function put(parent, ...children) {
  parent.replaceChildren();
  children.forEach((child) => add(parent, child));
}

/** Sets a text only if it is another one: readers would say a live text again otherwise. */
export function say(element, text) {
  if (element.textContent !== text) element.textContent = text;
}

/**
 * Brings the children of a list in line with the items and keeps those that stay, with their focus and their pictures. When the one with
 * the focus is gone, the one in its place gets it, so that the arrow keys go on from there.
 * `make` builds one and `update` fills it, also right after it was made.
 */
export function keyed(parent, items, keyOf, make, update) {
  const old = new Map();
  for (const child of parent.children) old.set(child.dataset.key, child);
  const focused = parent.contains(document.activeElement) ? document.activeElement : null;
  const place = [...parent.children].findIndex((child) => child.contains(focused));
  const wanted = new Set(items.map(keyOf));
  for (const [key, element] of old) {
    if (wanted.has(key)) continue;
    element.remove();
    old.delete(key);
  }
  let at = parent.firstElementChild;
  items.forEach((item, index) => {
    const key = keyOf(item, index);
    let element = old.get(key);
    if (element) {
      old.delete(key);
    } else {
      element = make(item, index);
      element.dataset.key = key;
    }
    update?.(element, item, index);
    if (element === at) {
      at = at.nextElementSibling;
    } else {
      parent.insertBefore(element, at);
    }
  });
  // An element that is moved loses the focus.
  if (!focused || document.activeElement === focused) return;
  (focused.isConnected ? focused : parent.children[Math.min(place, parent.children.length - 1)])?.focus({ preventScroll: true });
}

/** Runs once things have calmed down. */
export function calmly(work, after) {
  let timer = 0;
  const later = (...values) => {
    clearTimeout(timer);
    timer = setTimeout(() => work(...values), after);
  };
  later.stop = () => clearTimeout(timer);
  return later;
}

export const wait = (ms) => new Promise((done) => setTimeout(done, ms));
