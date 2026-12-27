// What can be done with apps: their menu, and the dialogs that belong to it.

import { call } from './bridge.js';
import { PRESETS } from './colors.js';
import { chooser, field, open, question, textbox, tick } from './dialogs.js';
import { calmly, h } from './dom.js';
import { picture, sourceOf } from './icons.js';
import { colorChoice, customColor, glyphChoice } from './look.js';
import { app, navigate, state } from './state.js';
import { N, T } from './text.js';
import { uninstallApps } from './uninstall.js';

export const launch = (id, asAdmin = false) => call('launch', { id, asAdmin });

const nameOf = (ids) => (ids.length === 1 ? app(ids[0])?.name : null) ?? '';

// ---- The menu ----------------------------------------------------------------------------------

function colorsOf(ids, now) {
  const paint = (color) => call('set_color', { ids, color });
  const ends = state.settings.accent;
  return [
    { text: T('Default'), sign: '\uE8D2', isChosen: !now, run: () => paint(null) },
    null,
    ...PRESETS.map(([name, hex]) => ({ text: T(name), color: hex, isChosen: now?.toUpperCase() === hex, run: () => paint(hex) })),
    null,
    {
      text: T('More colors…'),
      sign: '\uE790',
      run: async () => {
        const title = ids.length === 1 ? T('Color of “{0}”', nameOf(ids)) : T('Color of these names');
        const color = await customColor(title, now ?? ends);
        if (color) paint(color);
      },
    },
  ];
}

/** The entries for one or several apps. `page` is where they were clicked. */
export async function appEntries(ids, page) {
  const apps = ids.map(app).filter(Boolean);
  if (!apps.length) return [];
  const one = apps.length === 1 ? apps[0] : null;
  const [details, inside] = await Promise.all([one && call('details', { id: one.id }), call('collections_of', { ids })]);
  const isFavorite = apps.every((each) => each.favorite);
  const isHidden = apps.every((each) => each.hidden);
  const category = apps.every((each) => each.category === apps[0].category) ? apps[0].category : null;
  const color = apps.every((each) => each.color === apps[0].color) ? apps[0].color : null;
  const [kind, collection] = (page ?? '').split(':');

  return [
    ...(one ? [
      { text: T('Open'), sign: '\uE8A7', keys: 'Enter', run: () => launch(one.id) },
      { text: T('Run as administrator'), sign: '\uE7EF', keys: 'Ctrl+Enter', isOff: !details?.canRunAsAdmin, run: () => launch(one.id, true) },
      { text: T('Open file location'), sign: '\uE838', isOff: !details?.canOpenLocation, run: () => call('open_location', { id: one.id }) },
      { text: T('Create desktop shortcut'), sign: '\uE71B', run: () => call('make_shortcut', { id: one.id }) },
      null,
    ] : []),
    {
      text: isFavorite ? T('Remove from favorites') : T('Add to favorites'),
      sign: isFavorite ? '\uE8D9' : '\uE734',
      run: () => call('set_favorite', { ids, on: !isFavorite }),
    },
    {
      text: T('Add to collection'),
      sign: '\uE8B7',
      inside: [
        ...state.library.collections.map(({ id, name }) => ({
          text: name,
          isTicked: inside?.includes(id) ?? false,
          run: () => call('set_in_collection', { id, ids, on: !inside?.includes(id), says: false }),
        })),
        null,
        { text: T('New collection…'), sign: '\uE710', run: () => editCollection(null, ids) },
      ],
    },
    {
      text: T('Category'),
      sign: '\uE8EC',
      inside: [
        ...state.library.categories.map(({ id, name }) => ({
          text: name, isChosen: id === category, run: () => call('set_category', { ids, category: id, says: false }),
        })),
        null,
        apps.some((each) => each.isMoved) && {
          text: T('Back to automatic'), sign: '\uE777', run: () => call('set_category', { ids, category: null, says: false }),
        },
        { text: T('New category…'), sign: '\uE710', run: () => editCategory(null, ids) },
      ],
    },
    { text: T('Name color'), sign: '\uE790', inside: colorsOf(ids, color) },
    kind === 'collection' && {
      text: T('Take out of this collection'),
      sign: '\uE738',
      run: () => call('set_in_collection', { id: collection, ids, on: false, says: false }),
    },
    null,
    one && { text: T('Edit details…'), sign: '\uE70F', keys: 'F2', run: () => editApp(one.id) },
    {
      text: isHidden ? T('Show again') : T('Hide'),
      sign: isHidden ? '\uE7B3' : '\uED1A',
      run: () => call('set_hidden', { ids, hidden: !isHidden }),
    },
    { text: T('Remove from launcher'), sign: '\uE74D', run: () => call('remove_apps', { ids }) },
    null,
    one?.canBurn && { text: T('Burn it (force uninstall)…'), sign: '\uECAD', run: () => uninstallApps(ids, true) },
  ];
}

// ---- Details -----------------------------------------------------------------------------------

export async function editApp(id) {
  const item = app(id);
  const now = await call('details', { id });
  if (!item || !now) return;

  let icon = 'keep';
  const preview = h('span.preview', {}, picture(item.name, sourceOf(item), 56));
  const noPicture = h('p.quiet-text', { role: 'status' });
  const original = h('button', {
    disabled: !now.hasOwnIcon,
    onclick: () => {
      icon = 'original';
      original.disabled = true;
      noPicture.textContent = '';
      preview.replaceChildren(picture(now.originalName, `${sourceOf(item)}&original`, 56));
    },
  }, T('Use original'));
  const other = h('button', {
    onclick: async () => {
      const address = await call('pick_icon');
      if (address === null || address === undefined) return;
      noPicture.textContent = address ? '' : T('There is no picture in that file.');
      if (!address) return;
      icon = 'picked';
      original.disabled = false;
      preview.replaceChildren(picture(item.name, address, 56));
    },
  }, T('Change icon…'));

  const name = textbox({ value: now.name ?? '', placeholder: now.originalName, maxLength: 120 });
  let category = now.category;
  const categories = [[null, T('Automatic ({0})', now.automaticCategory)], ...state.library.categories.map((one) => [one.id, one.name])];
  const target = textbox({ value: now.target ?? '', placeholder: now.originalTarget, dir: 'ltr' });
  const args = textbox({ value: now.arguments ?? '', placeholder: now.originalArguments ?? T('None'), dir: 'ltr' });
  const folder = textbox({ value: now.folder ?? '', placeholder: now.originalFolder ?? T("The program's own folder"), dir: 'ltr' });
  const admin = tick(T('Always run as administrator'), { checked: now.alwaysAdmin, disabled: !now.alwaysAdmin && !now.canRunAsAdmin });

  const dialog = open({
    title: item.name,
    width: 480,
    confirm: T('Save'),
    cancel: T('Cancel'),
    focus: name,
    body: [
      h('div.icon-row', {}, preview, h('div.buttons', {}, other, original), noPicture),
      field(T('Name'), name),
      field(T('Category'), chooser(categories, category, (value) => (category = value), T('Category'))),
      h('details.fold', { open: !!(now.target || now.arguments || now.folder || now.alwaysAdmin) },
        h('summary', {}, T('How it starts')),
        field(T('Program or link'), target), field(T('Arguments'), args), field(T('Start in'), folder), admin),
      h('ul.facts', {}, now.facts.map((fact) => h('li', { dir: 'auto' }, fact))),
    ],
  });
  if (!(await dialog?.done)) return;
  call('edit_app', {
    id,
    edits: {
      name: name.value, category, icon, target: target.value, arguments: args.value, folder: folder.value, alwaysAdmin: admin.box.checked,
    },
  });
}

export async function addApp() {
  const target = textbox({ placeholder: T('{0} or {1}', 'C:\\Tools\\app.exe', 'steam://rungameid/…'), dir: 'ltr' });
  const name = textbox({ maxLength: 120 });
  const args = textbox({ dir: 'ltr' });
  const folder = textbox({ placeholder: T("The program's own folder"), dir: 'ltr' });
  const problem = h('p.problem', { role: 'status' });
  let isNamed = false;
  name.addEventListener('input', () => (isNamed = name.value !== ''));
  const look = async () => {
    const found = await call('check_target', { text: target.value });
    if (!isNamed && found) name.value = found.name;
    dialog.setOff(!target.value.trim() || !name.value.trim());
    return found;
  };
  target.addEventListener('input', () => {
    problem.textContent = '';
    look();
  });
  name.addEventListener('input', () => dialog.setOff(!target.value.trim() || !name.value.trim()));
  const browse = h('button', {
    onclick: async () => {
      const path = await call('pick_program');
      if (!path) return;
      target.value = path;
      look();
    },
  }, T('Browse…'));
  const dialog = open({
    title: T('Add an app'),
    width: 480,
    confirm: T('Add'),
    cancel: T('Cancel'),
    isOff: true,
    focus: target,
    body: [
      h('div.beside', {}, field(T('Program, file or link'), target), browse),
      problem,
      field(T('Name'), name), field(T('Arguments (optional)'), args), field(T('Start in (optional)'), folder),
    ],
    onConfirm: async () => {
      if ((await look())?.exists) return true;
      problem.textContent = T('There is no file at that path.');
      target.focus();
      return false;
    },
  });
  if (await dialog?.done) call('add_app', { name: name.value, target: target.value, arguments: args.value, folder: folder.value });
}

// ---- Collections and categories ----------------------------------------------------------------

/** A new one with these apps in it, or changes one. */
export async function editCollection(collection, apps = []) {
  const name = textbox({ value: collection?.name ?? '', maxLength: 60 });
  const color = colorChoice(collection?.color ?? PRESETS[state.library.collections.length % PRESETS.length][1]);
  const sign = glyphChoice(collection?.glyph ?? '\uE8B7');
  const dialog = open({
    title: collection ? T('Edit collection') : T('New collection'),
    confirm: collection ? T('Save') : T('Create'),
    cancel: T('Cancel'),
    isOff: !collection,
    focus: name,
    body: [field(T('Name'), name), color, sign],
  });
  name.addEventListener('input', () => dialog?.setOff(!name.value.trim()));
  if (!(await dialog?.done)) return;
  const id = await call('save_collection', { id: collection?.id ?? null, name: name.value.trim(), glyph: sign.value, color: color.value, apps });
  if (!collection && !apps.length && id) opened(`collection:${id}`);
}

export async function editCategory(category, apps = []) {
  const name = textbox({ value: category?.name ?? '', maxLength: 60 });
  const sign = glyphChoice(category?.glyph ?? '\uE8EC');
  const dialog = open({
    title: category ? T('Rename category') : T('New category'),
    confirm: category ? T('Save') : T('Create'),
    cancel: T('Cancel'),
    isOff: !category,
    focus: name,
    body: [field(T('Name'), name), sign],
  });
  name.addEventListener('input', () => dialog?.setOff(!name.value.trim()));
  if (!(await dialog?.done)) return;
  const id = await call('save_category', { id: category?.id ?? null, name: name.value.trim(), glyph: sign.value, apps });
  if (!category && !apps.length && id) opened(`category:${id}`);
}

/** A new one is opened as soon as the library knows it. */
function opened(page) {
  const go = calmly(() => navigate(page), 140);
  go();
}

export function groupEntries(page) {
  const [kind, id] = page.split(':');
  if (kind === 'collection') {
    const all = state.library.collections;
    const at = all.findIndex((one) => one.id === id);
    if (at < 0) return [];
    return [
      { text: T('Edit…'), sign: '\uE70F', run: () => editCollection(all[at]) },
      { text: T('Move up'), sign: '\uE74A', isOff: at === 0, run: () => call('move_collection', { id, down: false }) },
      { text: T('Move down'), sign: '\uE74B', isOff: at === all.length - 1, run: () => call('move_collection', { id, down: true }) },
      {
        text: T('Delete collection…'),
        sign: '\uE74D',
        run: async () => {
          const text = T('The apps in it stay installed and stay in NaRa. Only the collection goes away.');
          if (await question(T('Delete “{0}”?', all[at].name), text, T('Delete'))) call('delete_collection', { id });
        },
      },
      null,
    ];
  }
  const own = kind === 'category' && state.library.categories.find((one) => one.id === id && !one.builtIn);
  if (!own) return [];
  return [
    { text: T('Rename…'), sign: '\uE70F', run: () => editCategory(own) },
    { text: T('Delete category'), sign: '\uE74D', run: () => call('delete_category', { id }) },
    null,
  ];
}

// ---- The desktop -------------------------------------------------------------------------------

export async function tidyDesktop() {
  const [found, more] = await Promise.all([call('find_shortcuts'), call('settings_more')]);
  if (!found) return;
  if (!found.length) {
    open({ title: T('Your desktop is already tidy'), body: h('p', {}, T('There are no app shortcuts on it that NaRa could take over.')), cancel: T('Close'), isSafe: true });
    return;
  }
  const boxes = found.map((one) => tick(one.name, { checked: true }));
  const chosen = () => found.filter((_, at) => boxes[at].box.checked).map((one) => one.path);
  const words = () => N(chosen().length, 'Move {0} shortcut', 'Move {0} shortcuts');
  const all = tick(N(found.length, 'All {0} shortcuts', 'All {0} shortcuts'), { checked: true });
  const update = () => {
    const count = chosen().length;
    all.box.checked = count === found.length;
    all.box.indeterminate = count > 0 && count < found.length;
    dialog.set({ confirm: words(), isOff: count === 0 });
  };
  all.box.addEventListener('change', () => {
    boxes.forEach(({ box }) => (box.checked = all.box.checked));
    update();
  });
  const list = h('div.ticks', { onchange: update }, boxes);
  const dialog = open({
    title: T('Tidy your desktop'),
    width: 460,
    confirm: words(),
    cancel: T('Cancel'),
    body: [
      h('p', { dir: 'auto' }, T('NaRa already opens these apps, so their desktop shortcuts can go. They move to {0}, and you can put them back from Settings at any time. Your files and folders stay where they are.', more?.documents ?? '')),
      found.some((one) => one.isPublic) && h('p.quiet-text', {}, T('Some belong to all users of this PC, so Windows may ask for permission once.')),
      found.length > 1 && all,
      list,
    ],
  });
  if (await dialog?.done) call('tidy', { paths: chosen() });
}

