// Tapes and disks: DECtape, paper tape, RK05, RX01, RF08, and the software library.
import { KIND, KEY } from './machine.js';
import { el, button, ask } from './media-dom.js';
import { Drive } from './media-drive.js';
import { Transport } from './media-dectape.js';
import { PaperUnit } from './media-paper.js';
import { DiskUnit } from './media-disk.js';
import { mountLibrary } from './media-library.js';
import { store } from './media-store.js';

const UNITS = { [KIND.reader]: 1, [KIND.punch]: 1, [KIND.dectape]: 8, [KIND.rk05]: 4, [KIND.rx01]: 2, [KIND.rf08]: 1 };
const SAVE_EVERY = 3000;

export function mountMedia(root, machine) {
  const views = [];
  let library = null, broken = '';
  const drives = Object.fromEntries(Object.entries(UNITS).map(([kind, n]) =>
    [kind, Array.from({ length: n }, (_, unit) => new Drive(machine, +kind, unit, changed))]));
  const all = Object.values(drives).flat();

  function changed(d) {
    if (d.status.loaded) reveal(d);
    for (const v of views) if (v.drive === d) v.update();
    library?.update();
    notice();
  }

  // ---- DECtape: a TU56 has two transports, up to four TU56 on a TC08
  const tapes = [];
  const tapeRow = el('div.tu-drives');
  const moreTapes = button('Show another DECtape drive', addTU56);
  function addTU56() {
    const pair = [0, 1].map(() => {
      const used = new Set(tapes.map(t => t.drive));
      const t = new Transport(drives[KIND.dectape].find(d => !used.has(d)), turnUnit);
      tapes.push(t); views.push(t);
      return t.el;
    });
    tapeRow.append(el('div.tu-frame', {}, ...pair));
    moreTapes.hidden = tapes.length === 8;
  }
  // The unit switch moves the tape to another unit number. If another transport on
  // the page has that number, the two change places, so no number exists twice.
  async function turnUnit(t, unit) {
    const from = t.drive, to = drives[KIND.dectape][unit], other = tapes.find(x => x.drive === to);
    const ok = await from.attempt(() => from.swap(to));
    if (ok) {
      other?.use(from);
      t.use(to);
    } else t.unit.value = from.unit;
    changed(from); changed(to);
  }

  // ---- disks
  const disks = el('div.dk-list');
  function disk(kind, unit, step) {
    const v = new DiskUnit(drives[kind][unit], step);
    views.push(v);
    return v.el;
  }
  const moreDisks = button('Show RK05 disks 2 and 3', addDisks);
  function addDisks() {
    if (moreDisks.hidden) return;
    moreDisks.hidden = true;
    disks.children[1].after(disk(KIND.rk05, 2, 'Cylinder'), disk(KIND.rk05, 3, 'Cylinder'));
  }

  /** Bring the drive onto the page if it is one of the hidden ones. */
  function reveal(d) {
    if (d.kind === KIND.dectape) while (tapes.length < 8 && !tapes.some(t => t.drive === d)) addTU56();
    if (d.kind === KIND.rk05 && d.unit > 1) addDisks();
  }

  // ---- page
  addTU56();
  const reader = new PaperUnit(drives[KIND.reader][0], {
    title: 'Paper tape reader', head: 0.5, empty: 'No tape',
    controls: {
      blank: null,
      extra: (d, act) => [
        act('Load and start', loadTape, 'is-main'),
        act('Boot with RIM loader', () => d.boot()),
        act('Rewind', async () => d.mount(d.title(), await machine.image(d.kind, 0))),
      ],
    },
  });
  async function loadTape() {
    const bytes = await machine.image(KIND.reader, 0);
    await machine.key(KEY.stop);
    const at = await machine.loadBin(bytes);
    await machine.reset(at);
    await machine.key(KEY.start);
  }
  const punch = new PaperUnit(drives[KIND.punch][0], {
    title: 'Paper tape punch', head: 0.82, empty: 'No tape',
    controls: {
      blank: 'New tape',
      extra: (d, act) => [act('Move to the reader', async () => {
        const to = reader.drive;
        await to.mount(d.title().replace(/^Blank/, 'Punched'), await machine.image(d.kind, 0));
        changed(to);
        await d.mount('', new Uint8Array());
      })],
    },
  });
  views.push(reader, punch);
  disks.append(
    disk(KIND.rk05, 0, 'Cylinder'), disk(KIND.rk05, 1, 'Cylinder'),
    disk(KIND.rx01, 0, 'Track'), disk(KIND.rx01, 1, 'Track'), disk(KIND.rf08, 0, 'Track'));

  const kept = el('div.md-kept');
  const shelf = el('div.md-library');
  root.classList.add('media');
  root.replaceChildren(
    shelf,
    el('div.md-tapes', {}, tapeRow, moreTapes),
    el('div.md-paper', {}, reader.el, punch.el),
    el('div.md-disks', {}, el('h3', {}, 'Disks'), disks, moreDisks),
    kept);
  // A file dropped beside a drive must not replace the page
  for (const type of ['dragover', 'drop']) root.addEventListener(type, e => e.preventDefault());

  machine.addEventListener('frame', () => {
    const now = performance.now();
    for (const v of views) v.frame(now);
  });

  // ---- keeping changes in the browser
  function notice() {
    const saved = all.filter(d => d.saved);
    const text = broken ? `Changes cannot be kept in this browser (${broken}). Download what you need before you close the page.`
      : saved.length ? `Kept in this browser, also after a reload: ${saved.map(d => d.label).join(', ')}.`
      : 'Changed tapes and disks are kept in this browser, also after a reload.';
    if (kept.dataset.text === text) return;
    kept.dataset.text = text;
    kept.replaceChildren(el('p', {}, text));
    if (saved.length) {
      kept.append(button('Discard all changes', async () => {
        const answer = await ask('Every changed tape and disk goes back to its contents when it was mounted.',
          [['no', 'Keep the changes', 'is-main'], ['yes', 'Discard all changes']]);
        if (answer === 'yes') for (const d of all.filter(d => d.saved)) await d.attempt(() => d.discard());
      }));
    }
  }

  let saving = false;
  async function saveAll(force) {
    if (saving && !force) return;
    saving = true;
    try {
      await Promise.all(all.map(d => d.save(force)));
      broken = '';
    } catch (e) { broken = e?.message ?? String(e); }
    saving = false;
    notice();
  }

  async function begin() {
    try {
      for (const r of await store.all()) await drives[r.kind]?.[r.unit]?.restore(r).catch(() => {});
    } catch (e) { broken = e?.message ?? String(e); }
    setInterval(saveAll, SAVE_EVERY);
    document.addEventListener('visibilitychange', () => { if (document.hidden) saveAll(true); });
    addEventListener('pagehide', () => saveAll(true));
    library = await mountLibrary(shelf, machine, (kind, unit) => drives[kind]?.[unit]);
    library.update();
  }
  notice();
  begin();
}
