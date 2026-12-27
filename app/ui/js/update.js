// New versions of NaRa: the sign in the sidebar, the card in the settings and the dialog.

import { call, on } from './bridge.js';
import { isDialogOpen, open, whenFree } from './dialogs.js';
import { glyph, h, put, say } from './dom.js';
import { state, watch } from './state.js';
import { T } from './text.js';

export function updateHint() {
  const words = h('span.words');
  const button = h('button.accent.update', { onclick: showUpdate }, glyph('\uE896'), words);
  const draw = () => {
    const { found } = state.update;
    button.hidden = !found;
    if (!found) return;
    say(words, T('Update to {0}', found.version));
    button.title = words.textContent;
  };
  watch('update', draw);
  draw();
  return button;
}

let working = null;
/** After so long nobody has to wait any more, in milliseconds: a setup can hang, and a download can take hours. */
const PATIENCE = 90_000;
/** The dialog that stays until NaRa is updated, with the version it is about. */
let blocking = null;

function drawProgress({ text, share, isError, isOutdated, isInstalling }) {
  const { dialog, status, bar, page, isRequired } = working;
  working.hasFailed = isError;
  working.hasBegun = true;
  say(status, text);
  status.classList.toggle('problem', isError);
  bar.hidden = isError;
  if (share === null) bar.removeAttribute('value');
  else bar.value = share;
  if (isInstalling && !working.isInstalling) {
    working.isInstalling = true;
    working.wait();
    dialog.set({ cancel: isRequired ? null : T('Hide') });
  }
  if (isError) {
    page.hidden = false;
    working.stop();
    dialog.set({ other: null, confirm: isOutdated ? null : T('Try again'), cancel: isRequired && !isOutdated ? T('Use this version for now') : T('Close') });
  }
}

async function show(isByItself) {
  // One may be on its way since before this page was made, or behind "Hide".
  const { found, canInstall, isRequired, progress } = (await call('updates')) ?? state.update;
  if (!found || (isByItself && !isRequired)) return;
  const about = canInstall
    ? T('The download is {0}. NaRa then closes and opens again by itself. Your settings and favorites stay.', found.size)
    : T("This copy of NaRa wasn't installed by its setup, so it can't replace itself. Get the new version from the download page.");
  const status = h('p.quiet-text', { role: 'status' }, about);
  const notes = h('div.notes', { dir: 'auto', tabIndex: 0 }, found.notes || T('There is no description of this version.'));
  const bar = h('progress', { max: 1, hidden: true, 'aria-label': T('Download') });
  const page = h('button.link', { hidden: true, onclick: () => call('open_download_page') }, T('Get it from the download page instead'));
  const work = () => {
    let timer = 0;
    const stop = () => clearTimeout(timer);
    const wait = () => {
      stop();
      if (isRequired) timer = setTimeout(() => working === mine && dialog.set({ other: T('Use this version for now') }), PATIENCE);
    };
    const mine = (working = { dialog, status, bar, page, isRequired, wait, stop });
    wait();
    dialog.set({ confirm: null, other: null, cancel: T('Cancel'), isFirm: false });
  };
  const begin = () => {
    if (!canInstall) {
      call('open_download_page');
      return true;
    }
    page.hidden = true;
    work();
    const mine = working;
    call('update_now').then(() => {
      // Refused before it began, and a message says why.
      if (working === mine && !mine.hasBegun) dialog.close(false);
    });
    return false;
  };
  const giveUp = () => {
    call('update_stop');
    return call('update_excuse');
  };
  const leave = async () => {
    const own = working?.dialog === dialog ? working : null;
    if (isRequired && !own) {
      call('quit');
      return false;
    }
    if (isRequired && own.hasFailed) {
      await giveUp();
      return true;
    }
    call('update_stop');
    if (!isRequired) return true;
    // Back to the question. The second half of a double click on "Cancel" must not quit NaRa.
    own.stop();
    working = null;
    say(status, about);
    bar.hidden = true;
    dialog.set({ confirm: T('Update now'), other: null, cancel: T('Quit NaRa'), isFirm: true });
    dialog.pause();
    setTimeout(() => !dialog.isOver && !working && dialog.set({}), 700);
    return false;
  };
  const dialog = open({
    title: T('NaRa {0} is ready', found.version),
    width: 500,
    confirm: canInstall ? T('Update now') : T('Open download page'),
    cancel: isRequired ? T('Quit NaRa') : T('Later'),
    isFirm: isRequired,
    body: [
      isRequired && h('p', {}, T('Update NaRa to go on using it. It takes a moment.')),
      h('h3', {}, T("What's new")),
      notes, status, bar, page,
    ],
    onConfirm: begin,
    onOther: giveUp,
    onClose: leave,
    // It comes without being asked for: a key that was meant for something else must not begin it.
    focus: isByItself ? false : undefined,
  });
  if (!dialog) return;
  dialog.done.then(() => {
    if (working?.dialog !== dialog) return;
    working.stop();
    working = null;
  });
  if (isRequired) {
    const mine = (blocking = { dialog, version: found.version });
    dialog.done.then(() => blocking === mine && (blocking = null));
  }
  if (progress) {
    work();
    drawProgress(progress);
  }
}

export const showUpdate = () => show(false);

/** NaRa cannot be used without the update: asks for it as soon as nothing else is open. */
export function insist() {
  const { isRequired, found } = state.update;
  if (blocking) {
    // It was withdrawn, or there is a newer one.
    if (!working && (!isRequired || found.version !== blocking.version)) blocking.dialog.close(false);
  } else if (isRequired && !isDialogOpen()) show(true);
}

export function listenForUpdates() {
  watch('update', insist);
  whenFree(insist);
  return [on('updating', (progress) => {
    if (working && progress) drawProgress(progress);
    else working?.dialog.close(false);
    if (!progress) working = null;
  }), on('open-update', showUpdate)];
}

/** For the settings. */
export function updateCard() {
  const about = h('span.about', { role: 'status', dir: 'auto' });
  const ring = h('span.ring', { 'aria-hidden': 'true' });
  const button = h('button', {
    onclick: () => (state.update.found ? showUpdate() : call('check_updates')),
  });
  const element = h('div.setting', {}, glyph('\uE946'), h('span.two', {}, h('span.name', {}, T('Your version')), about), ring, button);
  const draw = () => {
    const { status, isChecking, found } = state.update;
    say(about, status ?? '');
    ring.hidden = !isChecking;
    button.disabled = isChecking;
    put(button, found ? T('Update') : T('Check now'));
    button.classList.toggle('accent', !!found);
    button.setAttribute('aria-label', found ? T('Update to {0}', found.version) : T('Check for updates now'));
  };
  watch('update', draw);
  draw();
  return element;
}
