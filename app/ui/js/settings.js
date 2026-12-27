// The settings. Each change acts at once.

import { tidyDesktop } from './apps.js';
import { call } from './bridge.js';
import { FIRE, PRESETS } from './colors.js';
import { chooser, question, toggle } from './dialogs.js';
import { glyph, h, put, say } from './dom.js';
import { keyName } from './keys.js';
import { customColor } from './look.js';
import { chooseParts } from './sidebar.js';
import { change, state, watch } from './state.js';
import { N, T } from './text.js';
import { updateCard } from './update.js';
import { light } from './fire.js';

export function createSettings() {
  /** Everything that has to be looked at again after a change. */
  const drawers = [];
  let more = null;

  function row(sign, words, about, ...controls) {
    const line = h('span.about', { dir: 'auto' }, about ?? '');
    const element = h('div.setting', {}, glyph(sign), h('span.two', {}, h('span.name', { dir: 'auto' }, words), line), ...controls);
    line.hidden = !about;
    element.describe = (text) => {
      say(line, text ?? '');
      line.hidden = !text;
    };
    return element;
  }

  function onOff(sign, words, about, name, work = (on) => change({ [name]: on })) {
    const control = toggle(false, work, words);
    const element = row(sign, words, about, control);
    element.control = control;
    drawers.push(() => (control.checked = !!state.settings[name]));
    return element;
  }

  function choice(sign, words, about, name, choices, work = (value) => change({ [name]: value })) {
    const control = chooser(choices, state.settings[name], work, words);
    drawers.push(() => (control.selectedIndex = Math.max(0, choices.findIndex(([value]) => value === state.settings[name]))));
    return row(sign, words, about, control);
  }

  /** Nine colours, one that means "no own colour", and any other. */
  function color(sign, words, about, name, first, firstValue, what, others = []) {
    const swatches = h('div.swatches', { role: 'group', 'aria-label': words });
    const element = row(sign, words, about, swatches);
    element.classList.add('wide');
    const set = (value) => change({ [name]: value });
    drawers.push(() => {
      const now = state.settings[name] ?? null;
      const all = [[T(first), firstValue], ...[...others, ...PRESETS].map(([title, hex]) => [T(title), hex])];
      const isOwn = now && !all.some(([, value]) => value?.toLowerCase() === now.toLowerCase());
      const key = `${now}|${state.shown.windowsAccent}`;
      if (swatches.dataset.shows === key) return;
      swatches.dataset.shows = key;
      const had = [...swatches.children].indexOf(document.activeElement);
      const button = (title, value, look, work) => h('button.swatch', {
        title, 'aria-label': T('{0}, {1}', title, what), 'aria-pressed': String((value ?? null) === now || value?.toLowerCase() === now?.toLowerCase()),
        style: { background: look }, onclick: work,
      });
      put(swatches,
        all.map(([title, value]) => {
          const one = button(title, value, value?.startsWith('#') ? value : value ? state.shown.windowsAccent ?? '#0078D4' : null, () => set(value));
          if (!value) one.append(glyph('\uE8D2'));
          return one;
        }),
        h('button.swatch.own', {
          title: T('Custom {0}', what), 'aria-label': T('Custom {0}', what), 'aria-pressed': String(!!isOwn), style: { background: isOwn ? now : null },
          onclick: async () => {
            const chosen = await customColor(T('Custom color'), now);
            if (chosen) set(chosen);
          },
        }, glyph('\uE790')));
      if (had >= 0) swatches.children[had]?.focus();
    });
    return element;
  }

  const section = (words, ...rows) => h('section', {}, h('h2', {}, words), h('div.panel', {}, ...rows));

  // ---- The shortcut ----

  function hotkeyRow() {
    const button = h('button.keys', { dir: 'ltr' });
    const control = toggle(false, (on) => change({ hotkeyEnabled: on }), T('Global shortcut on'));
    const element = row('\uE765', T('Global shortcut'), ' ', button, control);
    let isRecording = false;
    const draw = () => {
      if (isRecording) return;
      const { settings, shown } = state;
      put(button, settings.hotkey.split('+').map((key) => h('kbd', {}, key.trim())));
      button.setAttribute('aria-label', T('Global shortcut: {0}. Change', settings.hotkey));
      control.checked = settings.hotkeyEnabled;
      element.describe(shown.hotkeyError ?? T('Works in any app. Click the button and press the keys you want.'));
      element.classList.toggle('troubled', !!shown.hotkeyError && settings.hotkeyEnabled);
    };
    const stop = () => {
      if (!isRecording) return;
      isRecording = false;
      delete document.body.dataset.recording;
      button.classList.remove('recording');
      call('record_hotkey', { on: false });
      draw();
    };
    button.addEventListener('click', () => {
      if (isRecording) return;
      isRecording = true;
      document.body.dataset.recording = '';
      button.classList.add('recording');
      put(button, T('Press keys…'));
      element.describe(T('Use Ctrl, Alt or Win with another key. Esc cancels.'));
      call('record_hotkey', { on: true });
    });
    button.addEventListener('blur', stop);
    const swallow = (event) => {
      if (!isRecording) return false;
      event.preventDefault();
      event.stopPropagation();
      return true;
    };
    button.addEventListener('keyup', swallow);
    button.addEventListener('keydown', async (event) => {
      if (!swallow(event) || event.repeat) return;
      const held = [event.ctrlKey && 'Ctrl', event.altKey && 'Alt', event.shiftKey && 'Shift', event.metaKey && 'Win'].filter(Boolean);
      if (event.key === 'Escape' && !held.length) return stop();
      const name = keyName(event);
      if (!name) {
        if (held.length) put(button, `${held.join(' + ')} + …`);
        return;
      }
      const isEnough = held.some((key) => key !== 'Shift') || /^F\d/.test(name);
      if (!isEnough) return element.describe(T('That needs Ctrl, Alt or Win held down as well.'));
      const isTaken = await call('set_hotkey', { text: [...held, name].join('+') });
      if (!isTaken) return element.describe(T("That shortcut can't be used."));
      isRecording = false;
      delete document.body.dataset.recording;
      button.classList.remove('recording');
      draw();
    });
    drawers.push(draw);
    return element;
  }

  // ---- The rows ----

  const languageButton = h('button.accent', { onclick: () => call('restart') }, T('Restart now'));
  const language = choice('\uE774', T('Language (اللغة)'), '', 'language', [['System', T('As in Windows')], ['English', 'English'], ['Arabic', 'العربية']]);
  language.lastElementChild.before(languageButton);
  drawers.push(() => {
    languageButton.hidden = !state.shown.waitsForRestart;
    language.describe(state.shown.waitsForRestart ? T('NaRa changes the language when it restarts.') : '');
  });

  const desktopFire = onOff('\uE7F4', T('Fire on the desktop'), ' ', 'flameOnDesktop');
  drawers.push(() => {
    const isDesktop = state.settings.desktopMode === 'Replace';
    desktopFire.control.disabled = isDesktop;
    desktopFire.describe(isDesktop
      ? T('Not while NaRa is your desktop.')
      : T('A small flame behind your windows. Drag it where you like, or click it to open NaRa.'));
  });

  const startup = onOff('\uE7E8', T('Start with Windows'), ' ', 'startWithWindows', (on) => call('start_with_windows', { on }).then(look));
  const putBack = h('button', { onclick: () => call('put_back').then(look) }, T('Put back'));
  const tidy = row('\uE74C', T('Tidy desktop shortcuts'), ' ', putBack, h('button', { onclick: () => tidyDesktop().then(look) }, T('Tidy…')));
  const iconsToggle = toggle(true, (visible) => call('set_desktop_icons', { visible }).then(look), T('Show desktop icons'));
  const scanButton = h('button', { onclick: () => call('rescan') }, T('Rescan now'));
  const scan = row('\uE72C', T('Rescan'), ' ', scanButton);
  drawers.push(() => {
    scan.describe(state.library.status);
    scanButton.disabled = state.library.isScanning;
  });

  const sources = h('div.ticks');
  const folders = h('div.lines');
  const lookFold = h('details.fold.setting-fold', {},
    h('summary', {}, glyph('\uE8FD'), h('span', {}, T('Where to look, and extra folders'))),
    sources,
    h('h3', {}, T('Extra folders')),
    h('p.quiet-text', {}, T('Point NaRa at folders with portable apps. It looks a few levels deep, never through the whole drive.')),
    folders,
    h('button', { onclick: () => call('add_folder') }, T('Add folder…')));
  const removed = h('div.lines');
  const removedTitle = h('span');
  const removedFold = h('details.fold.setting-fold', {}, h('summary', {}, glyph('\uE74D'), removedTitle), removed);
  const backup = row('\uE74E', T('Backup and transfer'), ' ', h('button', { onclick: importFile }, T('Import…')), h('button', { onclick: () => call('export_data') }, T('Export…')));

  const line = (text, words, title, work, isPath) => h('div.line-row', {},
    h('span.name', { dir: isPath ? 'ltr' : 'auto' }, text), h('button', { 'aria-label': title, onclick: work }, words));

  async function importFile() {
    const found = await call('import_pick');
    if (!found) return;
    const text = [T('Your current settings, favorites, collections, packs and edits are replaced by the ones in the file. NaRa backs up the current ones first.')];
    if (found.commands.length) {
      text.push(T('The file also decides what these start or where they come from. Import it only if you made it yourself or trust who did.'));
      // All of them, however many: a file that hides one bad command behind many good ones is the case that matters.
      text.push(h('ul.commands', { tabIndex: 0 }, found.commands.map((one) => h('li', { dir: 'ltr' }, one))));
    }
    if (await question(T('Import {0}?', found.name), text, T('Import'), { width: 520, isSafe: found.commands.length > 0 })) call('import_now');
  }

  async function clearHistory() {
    if (await question(T('Clear launch history?'), T('Recent and Most used start from zero. Favorites and collections stay.'), T('Clear'))) call('clear_history');
  }

  const minutes = [[15, T('15 minutes')], [60, T('Hour')], [360, T('6 hours')], [0, T('Never')]];
  const interval = choice('\uE823', T('Also check every'), T("A safety net for changes Windows doesn't announce."), 'rescanMinutes', minutes);
  drawers.push(() => {
    if (!minutes.some(([value]) => value === state.settings.rescanMinutes)) interval.lastElementChild.selectedIndex = 1;
  });

  const about = h('p.quiet-text', { dir: 'auto' }, T('NaRa {0} · Goes online only for its updates, for Get apps and for Packs', state.version));
  const element = h('div.page.settings', {},
    h('header.head', {}, h('h1', { tabIndex: -1 }, T('Settings'))),
    section(T('Appearance'),
      language,
      choice('\uE793', T('Theme'), '', 'theme', [['Dark', T('Dark')], ['Light', T('Light')], ['System', T('Follow Windows')]]),
      color('\uE790', T('Accent color'), T('Used for selection, highlights and switches.'), 'accent', 'Windows accent', 'system', T('accent color'), [FIRE]),
      color('\uE8A0', T('Sidebar color'), T('Home, Favorites, collections and categories on the left.'), 'sidebarColor', 'Default', null, T('sidebar color')),
      color('\uE8D2', T('Heading color'), T("Page and section titles. To color a single app's name, right-click the app."), 'headingColor', 'Default', null, T('heading color')),
      row('\uE71D', T('Sidebar and home page'), T('Choose which categories, collections and pages to show.'), h('button', { onclick: chooseParts }, T('Choose…'))),
      choice('\uEF1F', T('Window material'), state.shown.hasMica ? T('Mica picks up your wallpaper once and costs nothing. Acrylic blurs what is behind the window. Solid is plain.')
        : T('Mica needs Windows 11, so it looks like Solid on this PC. Acrylic blurs what is behind the window. Solid is plain.'), 'backdrop',
        [['Mica', T('Mica')], ['Acrylic', T('Acrylic blur')], ['Solid', T('Solid')]]),
      choice('\uE91B', T('Icon size'), '', 'iconScale', [['Small', T('Small')], ['Medium', T('Medium')], ['Large', T('Large')]]),
      onOff('\uE945', T('Animations'), T('Stays off while animation effects are off in Windows.'), 'animations'),
      onOff('\uECAD', T('Living fire'), T('Calm while the PC rests, wild while it works hard.'), 'flameFollowsPc'),
      desktopFire),
    section(T('Opening apps'),
      hotkeyRow(),
      choice('\uE721', T('The shortcut opens'), '', 'hotkeyAction', [['QuickSearch', T('Quick search')], ['Dashboard', T('The dashboard')]]),
      choice('\uE8B0', T('Open apps in the grid with'), T('Favorites, recent apps, lists and search results always open with one click.'), 'gridClick',
        [['Single', T('One click')], ['Double', T('Double-click')]]),
      onOff('\uE8A7', T('Hide NaRa after opening an app'), '', 'hideAfterLaunch')),
    section(T('Startup and tray'),
      startup,
      onOff('\uE921', T('Start minimized'), T('At sign-in, wait in the tray instead of opening the window.'), 'startMinimized'),
      onOff('\uE8BB', T('Closing keeps NaRa in the tray'), T('Off means the close button quits, and the global shortcut stops working.'), 'closeToTray'),
      onOff('\uE73F', T('Minimizing goes to the tray'), '', 'minimizeToTray')),
    section(T('Desktop'),
      tidy,
      row('\uE7F4', T('Show desktop icons'), T("The same switch as View, Show desktop icons in the desktop's own menu. It hides everything there, files included, and deletes nothing."), iconsToggle),
      choice('\uE737', T('Use NaRa as'), T('As a launcher it opens when you call it. As the desktop it fills the screen behind your other windows and opens at sign-in.'), 'desktopMode',
        [['Supplement', T('A launcher')], ['Replace', T('My desktop')]], (value) => call('set_desktop_mode', { replace: value === 'Replace' }).then(look))),
    section(T('Finding apps'),
      scan,
      onOff('\uE896', T('Notice installs right away'), T('Windows tells NaRa when something is installed or removed, so this uses no CPU while idle.'), 'watchForChanges'),
      interval,
      onOff('\uEA8F', T('Tell me about new apps'), '', 'notifyNewApps'),
      onOff('\uE770', T('Show Windows tools'), T('Character Map, Event Viewer and the like. Search finds them either way.'), 'showSystemTools'),
      onOff('\uE8A5', T('Show manuals, web links and uninstallers'), '', 'showHelpers'),
      lookFold),
    section(T('Updates'),
      onOff('\uE895', T('Check for updates'), T('Asks GitHub once a day if there is a newer NaRa, which you then have to install to go on. Nothing about you or your apps is sent.'), 'updateCheck'),
      updateCard()),
    section(T('Your data'),
      backup,
      row('\uE81C', T('Launch history'), T('Recent and Most used are built from it. It never leaves this PC.'), h('button', { onclick: clearHistory }, T('Clear'))),
      row('\uE8B7', T('Data folder'), '', h('button', { onclick: () => call('open_data') }, T('Open'))),
      removedFold),
    h('footer.about-line', {}, light(h('canvas.flame')), about, h('button', { onclick: () => call('quit') }, T('Quit NaRa'))));

  /** What lies outside of the settings, such as the desktop. */
  async function look() {
    more = await call('settings_more');
    if (more) drawMore();
  }

  function drawMore() {
    startup.control.checked = more.startup === 'On';
    startup.describe(more.startup === 'Blocked' ? T('Turned off in Task Manager. Switching it on here allows it again.') : '');
    iconsToggle.checked = more.areIconsVisible;
    putBack.hidden = !more.archived;
    tidy.describe(more.archived
      ? N(more.archived, '{0} shortcut is stored in {1}.', '{0} shortcuts are stored in {1}.', more.documents)
      : T('Move app shortcuts off the desktop. You choose which, and you can put them back.'));
    backup.describe([T('Settings, favorites, collections, packs and edits in one file.'), more.lastBackup && T('Last automatic backup: {0}.', more.lastBackup)]
      .filter(Boolean).join(' '));
    const had = [...sources.children].findIndex((one) => one.contains(document.activeElement));
    put(sources, more.sources.map((one) => h('label.check', {},
      h('input', { type: 'checkbox', checked: one.isOn, onchange: (event) => call('set_source', { id: one.id, on: event.target.checked }) }), h('span', {}, one.name))));
    if (had >= 0) sources.children[had]?.querySelector('input').focus();
    put(folders, state.settings.extraFolders.map((folder) => line(folder, T('Remove'), T('Remove {0}', folder), () => call('remove_folder', { folder }), true)));
    folders.hidden = !state.settings.extraFolders.length;
    removedFold.hidden = !more.removed.length;
    say(removedTitle, T('Removed from NaRa ({0})', more.removed.length));
    put(removed, more.removed.map(([id, name]) => line(name, T('Restore'), T('Restore {0}', name), () => call('restore_app', { id }))));
  }

  const isOpen = () => state.page === 'settings' && element.isConnected && !element.hidden;
  const draw = () => drawers.forEach((work) => work());
  watch('settings', () => {
    draw();
    if (isOpen()) look();
  });
  watch('library', () => {
    if (!isOpen()) return;
    draw();
    look();
  });
  draw();

  return { element, show: () => (draw(), look()), refresh() {}, focus: () => element.querySelector('h1').focus({ preventScroll: true }) };
}
