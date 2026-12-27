// New versions of NaRa: the sign in the sidebar, the card in the settings and the dialog.

import { call, on } from './bridge.js';
import { open } from './dialogs.js';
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

function drawProgress({ text, share, isError, isOutdated, isInstalling }) {
  const { dialog, status, bar, page } = working;
  working.hasBegun = true;
  say(status, text);
  status.classList.toggle('problem', isError);
  bar.hidden = isError;
  if (share === null) bar.removeAttribute('value');
  else bar.value = share;
  if (isInstalling) dialog.set({ cancel: T('Hide') });
  if (isError) {
    page.hidden = false;
    dialog.set({ confirm: isOutdated ? null : T('Try again'), cancel: T('Close') });
  }
}

export async function showUpdate() {
  // One may be on its way since before this page was made, or behind "Hide".
  const { found, canInstall, progress } = (await call('updates')) ?? state.update;
  if (!found) return;
  const status = h('p.quiet-text', { role: 'status' }, canInstall
    ? T('The download is {0}. NaRa then closes and opens again by itself. Your settings and favorites stay.', found.size)
    : T("This copy of NaRa wasn't installed by its setup, so it can't replace itself. Get the new version from the download page."));
  const bar = h('progress', { max: 1, hidden: true, 'aria-label': T('Download') });
  const page = h('button.link', { hidden: true, onclick: () => call('open_download_page') }, T('Get it from the download page instead'));
  const work = () => {
    working = { dialog, status, bar, page };
    dialog.set({ confirm: null, cancel: T('Cancel') });
  };
  const begin = () => {
    if (!canInstall) {
      call('open_download_page');
      return true;
    }
    page.hidden = true;
    work();
    call('update_now').then(() => {
      // Refused before it began, and a message says why.
      if (working?.dialog === dialog && !working.hasBegun) dialog.close(false);
    });
    return false;
  };
  const dialog = open({
    title: T('NaRa {0} is ready', found.version),
    width: 500,
    confirm: canInstall ? T('Update now') : T('Open download page'),
    cancel: T('Later'),
    body: [
      h('h3', {}, T("What's new")),
      h('div.notes', { dir: 'auto', tabIndex: 0 }, found.notes || T('There is no description of this version.')),
      status, bar, page,
    ],
    onConfirm: begin,
    onClose: () => {
      call('update_stop');
      working = null;
    },
  });
  if (dialog && progress) {
    work();
    drawProgress(progress);
  }
}

export function listenForUpdates() {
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
