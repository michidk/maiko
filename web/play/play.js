// Starts Redguard in the page: the player chooses their game folder, the page mounts it read-only,
// loads the files the game saved in earlier sessions from the browser's private storage and runs the
// game module built from their RGFX.EXE (see host.js for the imports it uses).
import * as host from './host.js';

const $ = id => document.getElementById(id);
const status = message => { $('status').textContent = message; };

export function supported() {
  const missing = [];
  if (typeof WebAssembly.Suspending !== 'function' || typeof WebAssembly.promising !== 'function') missing.push('WebAssembly JavaScript Promise Integration');
  if (!navigator.gpu) missing.push('WebGPU');
  if (!navigator.storage?.getDirectory) missing.push('private file storage');
  return missing;
}

/** The chosen files as `{ path, file }` with paths below the chosen folder, and the folder of RGFX.EXE. */
export function arrange(files) {
  const entries = files.map(file => ({ path: file.webkitRelativePath || file.name, file }));
  const executable = entries
    .filter(entry => entry.path.split('/').pop().toUpperCase() === 'RGFX.EXE')
    .sort((a, b) => a.path.length - b.path.length)[0];
  if (!executable) return null;
  const folder = executable.path.split('/').slice(0, -1).join('/');
  return { entries, executable: executable.file, game: `/install${folder ? `/${folder}` : ''}` };
}

async function storage() {
  const root = await navigator.storage.getDirectory();
  return root.getDirectoryHandle('redguard-saves', { create: true });
}

export async function start(files, compiled = null) {
  const arranged = arrange(files);
  if (!arranged) { status('That folder has no RGFX.EXE. Choose the Redguard folder from the GOG release or the CD.'); return; }
  if ($('choose')) $('choose').hidden = true;
  status('Loading your saved games…');
  await navigator.storage.persist?.().catch(() => false);
  const store = await storage();
  const saved = await host.loadSaved(store);
  // Files the game writes in its folder start from the installation's copies the first time.
  const known = new Set(saved.map(([relative]) => relative.toUpperCase()));
  for (const { path, file } of arranged.entries) {
    const full = `/install/${path}`;
    if (!full.startsWith(`${arranged.game}/`)) continue;
    const relative = full.slice(arranged.game.length + 1);
    if (host.writable(relative) && !known.has(relative.toUpperCase())) {
      saved.push([relative, new Uint8Array(await file.arrayBuffer())]);
    }
  }
  host.mount(arranged.entries, saved, arranged.game);
  const params = new URLSearchParams(location.search);
  host.options.args = ['--game-dir', arranged.game];
  if (params.has('skip-intro')) host.options.args.push('--skip-intro');
  const lines = [];
  host.listeners.log = line => { lines.push(line); if (lines.length > 200) lines.shift(); $('log').textContent = lines.join('\n'); };
  host.listeners.exit = code => { status(`Redguard exited (status ${code}).`); };
  status('Starting the game…');
  const source = params.get('game') || './game/maiko.js';
  let moduleUrl;
  let exports;
  try {
    if (compiled) {
      // A Blob holds the locally generated bindings. Imports still use our static host module.
      const hostUrl = new URL('./host.js', import.meta.url);
      hostUrl.search = new URL(import.meta.url).search;
      const js = new TextDecoder().decode(compiled['maiko.js']).replaceAll('from "maiko"', `from ${JSON.stringify(hostUrl.href)}`);
      moduleUrl = URL.createObjectURL(new Blob([js], { type: 'text/javascript' }));
    }
    const game = await import(moduleUrl || new URL(source, location.href).href);
    exports = await game.default({ module_or_path: compiled ? compiled['maiko_bg.wasm'] : new URL(source.replace(/\.js$/, '_bg.wasm'), location.href) });
  } finally {
    if (moduleUrl) URL.revokeObjectURL(moduleUrl);
  }
  host.attach(exports.memory, store);
  document.body.classList.add('playing');
  $('maiko').focus();
  status('');
  try {
    const code = await WebAssembly.promising(exports.maiko_main)();
    status(`Redguard exited (status ${code}).`);
  } catch (error) {
    console.error(error);
    status(`Redguard stopped: ${error.message}`);
  }
  document.body.classList.remove('playing');
}

const missing = typeof document === 'undefined' ? [] : supported();
if (typeof document === 'undefined' || !$('folder')) {
  // Imported by another page.
} else if (missing.length) {
  status(`This browser lacks ${missing.join(', ')}. Use a current Chrome or Edge.`);
} else {
  $('choose').hidden = false;
  $('folder').addEventListener('change', event => start([...event.target.files]).catch(error => { console.error(error); status(error.message); }));
}
