// Puts the page together: machine, panel, media, terminal, settings.
const $ = id => document.getElementById(id);

function notice(text) {
  const box = $('notice');
  box.hidden = false;
  box.className = 'notice';
  box.append(Object.assign(document.createElement('p'), { textContent: text }));
}

async function createMachine() {
  if (typeof WebAssembly !== 'object') {
    throw new Error('This browser has no WebAssembly, or it is switched off (some browsers do that in a strict or lockdown mode). Allow it for this page, or open the page in a current Firefox, Chrome, Edge or Safari.');
  }
  const { Machine } = await import('./machine.js');
  return Machine.create(undefined, { modelE: false });
}

/** One broken part must not take the others down. */
async function mount(id, file, name, machine) {
  try {
    return (await import(file))[name]($(id), machine);
  } catch (e) {
    console.error(e);
    $(id).textContent = `This part of the page did not start: ${e.message}`;
    return null;
  }
}

function mountControls(machine, panel, { DEMOS, runDemo }) {
  const buttons = DEMOS.map(demo => {
    const b = document.createElement('button');
    b.type = 'button';
    b.id = 'demo-' + demo.id;
    b.append(Object.assign(document.createElement('strong'), { textContent: demo.name }),
      Object.assign(document.createElement('span'), { textContent: demo.text }));
    b.addEventListener('click', () => {
      panel?.clearSingle();
      runDemo(machine, demo);
      buttons.forEach(x => x.toggleAttribute('aria-current', x === b));
    });
    const li = document.createElement('li');
    li.append(b);
    $('demos').append(li);
    return b;
  });

  const radios = (id, value, apply) => {
    for (const i of $(id).querySelectorAll('input')) {
      i.checked = i.value === value;
      i.addEventListener('change', () => apply(i.value));
    }
  };
  radios('speed', String(machine.speed), v => { machine.speed = Number(v); });
  radios('model', machine.modelE ? 'e' : 'i', v => machine.setModel(v === 'e'));
  $('reset').addEventListener('click', () => {
    machine.reset();
    buttons.forEach(x => x.removeAttribute('aria-current'));
  });
  for (const id of ['settings', 'programs']) $(id).hidden = false;
}

/** On narrow pages the bar at the top shows which part one is looking at. */
function watchParts() {
  const links = [...document.querySelectorAll('.parts a')];
  const seen = new Map();
  const watch = new IntersectionObserver(entries => {
    for (const e of entries) seen.set(e.target.id, e.isIntersecting);
    const now = links.find(a => seen.get(a.hash.slice(1)));
    for (const a of links) a === now ? a.setAttribute('aria-current', 'true') : a.removeAttribute('aria-current');
  }, { rootMargin: '-35% 0px -64% 0px' });
  for (const a of links) watch.observe($(a.hash.slice(1)));
}

try {
  watchParts();
  const machine = await createMachine();
  window.rusty8 = machine; // for the browser console and the tests
  const panel = await mount('panel', './panel.js', 'mountPanel', machine);
  mountControls(machine, panel, await import('./panel-demos.js'));
  machine.start();
  await Promise.all([
    mount('terminal', './terminal.js', 'mountTerminal', machine),
    mount('media', './media.js', 'mountMedia', machine).then(() => {
      // the list of software stands beside the drives, near the terminal
      const list = document.querySelector('#media .md-library');
      if (list) $('software').append(list);
      $('software').hidden = !list;
    }),
  ]);
} catch (e) {
  console.error(e);
  notice(e.message.startsWith('This browser') ? e.message : `The machine did not start. ${e.message}`);
}
