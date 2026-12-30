// The software list. media/bundled.json is part of the page; media/media.json, made by
// `./mk fetch`, takes its place where more files are at hand. An entry with `link` is not here:
// the visitor downloads it and opens the file, which then goes the same way as the others.
import { KIND, KEY } from './machine.js';
import { el, button } from './media-dom.js';

async function readList() {
  for (const name of ['media', 'bundled']) {
    try {
      const r = await fetch(`media/${name}.json`);
      if (r.ok) return await r.json();
    } catch { /* try the next one */ }
  }
  return null;
}

/** Ask for a file; resolves with its bytes. */
function pick() {
  return new Promise(resolve => {
    const input = el('input', { type: 'file' });
    input.addEventListener('change', async () => resolve(new Uint8Array(await input.files[0].arrayBuffer())));
    input.click();
  });
}

async function get(file) {
  const r = await fetch('media/' + file.split('/').map(encodeURIComponent).join('/'));
  if (!r.ok) throw new Error(`${file} could not be loaded (${r.status}).`);
  return new Uint8Array(await r.arrayBuffer());
}

/** `driveOf(kind, unit)` returns the drive and makes sure it is on the page. */
export async function mountLibrary(root, machine, driveOf) {
  const list = await readList();
  if (!Array.isArray(list) || !list.length) {
    root.append(el('p.md-hint', {}, 'Drop an image file on a drive to mount it.'));
    return { update() {} };
  }

  const note = el('p.md-note', { role: 'status' });
  const attempt = async action => {
    note.textContent = '';
    try { await action(); } catch (e) { note.textContent = e.message ?? String(e); }
  };
  const mountedIn = (drive, item) =>
    drive.status.loaded && drive.name === item.name;
  const nameOf = item => item.name ?? item.file.split('/').pop();
  /** False if the person would rather keep what is in the drive. */
  async function mount(item) {
    const drive = driveOf(KIND[item.kind], item.unit ?? 0);
    if (!drive) throw new Error(`${nameOf(item)}: there is no drive "${item.kind}" ${item.unit ?? 0}.`);
    if (!await drive.mayLose()) return false;
    await drive.mount(nameOf(item), item.bytes ?? await get(item.file), !!item.writeLock);
    drive.message = '';
    drive.onchange(drive);
    return true;
  }
  /** Other tapes and disks that the entry needs; those already mounted stay as they are. */
  async function mountOthers(item) {
    for (const other of item.mount ?? []) {
      const drive = driveOf(KIND[other.kind], other.unit ?? 0);
      if (!(drive && mountedIn(drive, { ...other, name: nameOf(other) })) && !await mount(other)) return false;
    }
    return true;
  }

  /** The buttons of an entry. The first one does what `Open file` does after choosing. */
  const actions = (item, buttons) => {
    if (!item.link) return buttons;
    const box = el('div.md-buttons');
    const open = button('Open file', async () => {
      item.bytes = await pick();
      box.replaceChildren(...buttons);
      buttons[0].click();
    });
    open.title = 'Choose the downloaded file, unpacked if it was an archive';
    box.append(el('a.md-btn', { href: item.link, target: '_blank', rel: 'noopener noreferrer' }, 'Download'), open);
    return [box];
  };

  const rows = list.map(item => {
    const where = el('span.lib-where');
    if (item.kind === 'bin') {
      const start = button('Load and start', () => attempt(async () => {
        const bytes = item.bytes ?? await get(item.file);
        if (!await mountOthers(item)) return;
        await machine.key(KEY.stop);
        const loaded = await machine.loadBin(bytes);
        const at = item.start ? parseInt(item.start, 8) : loaded;
        await machine.reset(at);
        await machine.key(KEY.start);
        where.textContent = `started at ${at.toString(8).padStart(5, '0')}`;
      }), 'is-main');
      return { item, where, el: row(item, where, ...actions(item, [start])) };
    }
    const drive = driveOf(KIND[item.kind], item.unit ?? 0);
    if (!drive) return null;
    const mounted = () => mountedIn(drive, item);
    const buttons = [button('Mount', () => attempt(async () => await mountOthers(item) && mount(item)))];
    const paper = item.kind === 'reader'; // starts with the RIM loader, always from the front of the tape
    if (drive.boots || paper) {
      buttons.unshift(button('Boot', () => attempt(async () => {
        if (await mountOthers(item) && (mounted() && !paper || await mount(item))) await drive.boot();
      }), 'is-main'));
    }
    return { item, where, drive, mounted, el: row(item, where, ...actions(item, buttons)) };
  }).filter(Boolean);
  root.append(el('h3', {}, 'Software'), el('ul.lib-list', {}, ...rows.map(r => r.el)), note);

  return {
    update() {
      for (const r of rows) if (r.drive) r.where.textContent = r.mounted() ? `in ${r.drive.label}` : '';
    },
  };
}

function row(item, where, ...buttons) {
  for (const b of buttons.flatMap(b => b.matches('div') ? [...b.children] : [b])) b.setAttribute('aria-label', `${b.textContent}: ${item.name}`);
  return el('li', {},
    el('div', {}, el('strong', {}, item.name), ' ', where, item.note ? el('p', {}, item.note) : null),
    el('div.md-buttons', {}, ...buttons));
}
