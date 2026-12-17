// The browser side of the game's host imports (`crates/runtime/rust/os/web/mod.rs`, module
// "maiko"). The game runs on this thread under JavaScript Promise Integration: the imports wrapped
// in `WebAssembly.Suspending` return promises that suspend the game until they settle; all others
// return at once.
//
// Files: the folder the player chose is mounted read-only at /install and read on demand in blocks.
// The files the game writes (its INI files, saves, logbook and map states) live in memory and are
// kept in the browser's private storage (OPFS), so they survive a reload.

const BLOCK = 1 << 20;
const CACHE_LIMIT = 192 * BLOCK;
const FILE = 1;
const DIRECTORY = 2;
const NOT_LOADED = -11;
const E = { NOENT: -2, ACCES: -13, EXIST: -17, NOTDIR: -20, ISDIR: -21, INVAL: -22 };

// Browsers without Promise Integration still load this module (play.js tells the player why the
// game cannot start), as does the test runner.
const Suspending = WebAssembly.Suspending ?? (function_ => function_);

let memory = null;
let state = null;
const decoder = new TextDecoder();
const encoder = new TextEncoder();

const bytes = (pointer, length) => new Uint8Array(memory.buffer, pointer, length);
const text = (pointer, length) => decoder.decode(bytes(pointer, length).slice());
const parentOf = path => path.slice(0, path.lastIndexOf('/')) || '/';
const nameOf = path => path.slice(path.lastIndexOf('/') + 1);

/** The files the game may change: those it writes in its own folder (`storage.rs` user_namespace). */
export function writable(relative) {
  if (relative.split('/').some(part => !part || /[ .]$|[\\:<>|"\0]/.test(part))) return false;
  // DOS folds ASCII letters only, as in Rust's to_ascii_uppercase.
  const upper = relative.replace(/[a-z]/g, letter => letter.toUpperCase());
  if (upper === 'SAVEGAME' || upper.startsWith('SAVEGAME/')) return true;
  if (upper.startsWith('MAPS/')) return !upper.slice(5).includes('/') && upper.endsWith('.TSG');
  return !upper.includes('/') && (upper === 'LOGBOOK.TXT' || upper.endsWith('.INI'));
}

class Node {
  constructor(kind, { blob = null, data = null, modified = Date.now() } = {}) {
    this.kind = kind;
    this.blob = blob;
    this.data = data;
    this.length = data ? data.length : blob ? blob.size : 0;
    this.modified = modified;
    this.children = kind === DIRECTORY ? new Map() : null;
  }
  get size() { return this.data ? this.length : this.blob ? this.blob.size : 0; }
}

/**
 * Builds the file system from the chosen files (`File` objects with `webkitRelativePath`, or
 * `{ path, file }` pairs) and the saved files. `gameRoot` is the folder holding RGFX.EXE, below
 * /install; saved files are stored relative to it.
 */
export function mount(files, saved, gameRoot) {
  const root = new Node(DIRECTORY);
  state = { root, handles: new Map(), next: 3, cache: new Map(), cached: 0, gameRoot, store: null, dirty: new Set() };
  for (const { path, file } of files) add(`/install/${path}`, new Node(FILE, { blob: file, modified: file.lastModified }));
  for (const [relative, data] of saved) add(`${gameRoot}/${relative}`, new Node(FILE, { data }));
  return state;
}

function add(path, node) {
  const parts = path.split('/').filter(Boolean);
  let directory = state.root;
  for (const part of parts.slice(0, -1)) {
    let next = directory.children.get(part);
    if (!next) { next = new Node(DIRECTORY); directory.children.set(part, next); }
    directory = next;
  }
  directory.children.set(parts[parts.length - 1], node);
}

function lookup(path) {
  let node = state.root;
  for (const part of path.split('/').filter(Boolean)) {
    if (node.kind !== DIRECTORY) return null;
    node = node.children.get(part);
    if (!node) return null;
  }
  return node;
}

/** The path below the game folder when the game may write it, else null. */
function userPath(path) {
  const prefix = `${state.gameRoot}/`;
  if (!path.startsWith(prefix)) return null;
  const relative = path.slice(prefix.length);
  return writable(relative) ? relative : null;
}

// Saving: changed files are written to OPFS shortly after the game stops writing them.
let saveTimer = 0;
function changed(path) {
  const relative = userPath(path);
  if (relative === null) return;
  state.dirty.add(relative);
  clearTimeout(saveTimer);
  saveTimer = setTimeout(persist, 250);
}

async function persist() {
  const store = state.store;
  if (!store) return;
  const pending = [...state.dirty];
  state.dirty.clear();
  for (const relative of pending) {
    try {
      const node = lookup(`${state.gameRoot}/${relative}`);
      const parts = relative.split('/');
      let directory = store;
      for (const part of parts.slice(0, -1)) directory = await directory.getDirectoryHandle(part, { create: true });
      const leaf = parts[parts.length - 1];
      if (!node) { await directory.removeEntry(leaf, { recursive: true }).catch(() => {}); continue; }
      if (node.kind === DIRECTORY) { await directory.getDirectoryHandle(leaf, { create: true }); continue; }
      const handle = await directory.getFileHandle(leaf, { create: true });
      const stream = await handle.createWritable();
      await stream.write(node.data ? node.data.subarray(0, node.length) : new Uint8Array(0));
      await stream.close();
    } catch (error) {
      console.error(`Could not keep ${relative} in browser storage`, error);
    }
  }
}

/** Reads every saved file below `directory` (an OPFS directory handle) as [relative path, bytes]. */
export async function loadSaved(directory, prefix = '') {
  const saved = [];
  for await (const [name, handle] of directory.entries()) {
    const relative = `${prefix}${name}`;
    if (handle.kind === 'directory') saved.push(...await loadSaved(handle, `${relative}/`));
    else saved.push([relative, new Uint8Array(await (await handle.getFile()).arrayBuffer())]);
  }
  return saved;
}

export function attach(instanceMemory, store) {
  memory = instanceMemory;
  state.store = store;
}

// Reading the player's files on demand, in blocks, keeping the most recently used.
function cached(node, block) {
  const entry = state.cache.get(node)?.get(block);
  if (entry) { entry.used = performance.now(); }
  return entry?.data;
}

async function load(node, block) {
  if (cached(node, block)) return;
  const start = block * BLOCK;
  const data = new Uint8Array(await node.blob.slice(start, Math.min(start + BLOCK, node.blob.size)).arrayBuffer());
  if (!state.cache.has(node)) state.cache.set(node, new Map());
  state.cache.get(node).set(block, { data, used: performance.now() });
  state.cached += data.length;
  while (state.cached > CACHE_LIMIT) {
    let oldest = null;
    for (const [owner, blocks] of state.cache) for (const [index, entry] of blocks) {
      if (!oldest || entry.used < oldest.entry.used) oldest = { owner, index, entry };
    }
    state.cache.get(oldest.owner).delete(oldest.index);
    state.cached -= oldest.entry.data.length;
  }
}

function writeStat(node, out) {
  const view = new Float64Array(memory.buffer, out, 3);
  view[0] = node.kind;
  view[1] = node.size;
  view[2] = node.modified;
}

function grow(node, length) {
  if (!node.data) node.data = new Uint8Array(0);
  if (length > node.data.length) {
    const data = new Uint8Array(Math.max(length, node.data.length * 2, 4096));
    data.set(node.data.subarray(0, node.length));
    node.data = data;
  }
}

function resize(node, length) {
  grow(node, length);
  if (length < node.length) node.data.fill(0, length, node.length);
  node.length = length;
}

export const maiko_fs_stat = (pointer, length, out) => {
  const node = lookup(text(pointer, length));
  if (!node) return E.NOENT;
  writeStat(node, out);
  return 0;
};

export const maiko_fs_fstat = (handle, out) => {
  const open = state.handles.get(handle);
  if (!open) return E.INVAL;
  writeStat(open.node, out);
  return 0;
};

export const maiko_fs_list = (pointer, length, out, capacity) => {
  const node = lookup(text(pointer, length));
  if (!node) return E.NOENT;
  if (node.kind !== DIRECTORY) return E.NOTDIR;
  const names = encoder.encode([...node.children.keys()].join('\0'));
  if (names.length <= capacity) bytes(out, names.length).set(names);
  return names.length;
};

export const maiko_fs_open = (pointer, length, flags) => {
  const path = text(pointer, length);
  const write = flags & 1, create = flags & 2, createNew = flags & 4, truncate = flags & 8;
  let node = lookup(path);
  if (node && createNew) return E.EXIST;
  if (node?.kind === DIRECTORY && write) return E.ISDIR;
  if (write || (!node && create)) {
    if (userPath(path) === null) return E.ACCES;
    const parent = lookup(parentOf(path));
    if (!parent || parent.kind !== DIRECTORY) return E.NOENT;
    if (!node) {
      if (!create && !createNew) return E.NOENT;
      node = new Node(FILE, { data: new Uint8Array(0) });
      parent.children.set(nameOf(path), node);
      changed(path);
    }
    // The game's own files are loaded at start, so writable files are always in memory.
    if (!node.data) return E.ACCES;
    if (truncate) { resize(node, 0); changed(path); }
  } else if (!node) {
    return E.NOENT;
  }
  const handle = state.next++;
  state.handles.set(handle, { node, path });
  return handle;
};

export const maiko_fs_dup = handle => {
  const open = state.handles.get(handle);
  if (!open) return E.INVAL;
  const copy = state.next++;
  state.handles.set(copy, { ...open });
  return copy;
};

export const maiko_fs_close = handle => { state.handles.delete(handle); };

export const maiko_fs_read = (handle, offset, out, length) => {
  const open = state.handles.get(handle);
  if (!open) return E.INVAL;
  const node = open.node;
  if (node.kind === DIRECTORY) return E.ISDIR;
  const end = Math.min(offset + length, node.size);
  if (end <= offset) return 0;
  if (node.data) {
    bytes(out, end - offset).set(node.data.subarray(offset, end));
    return end - offset;
  }
  for (let block = Math.floor(offset / BLOCK); block * BLOCK < end; block++) {
    if (!cached(node, block)) return NOT_LOADED;
  }
  let position = offset;
  while (position < end) {
    const block = Math.floor(position / BLOCK);
    const data = cached(node, block);
    const from = position - block * BLOCK;
    const count = Math.min(end - position, data.length - from);
    bytes(out + (position - offset), count).set(data.subarray(from, from + count));
    position += count;
  }
  return end - offset;
};

/** Loads the blocks of a read the game asked for (`maiko_fs_fetch`). */
export async function fetchBlocks(handle, offset, length) {
  const open = state.handles.get(handle);
  if (!open?.node.blob) return 0;
  counters.fetches++;
  const node = open.node;
  const end = Math.min(offset + length, node.size);
  const loads = [];
  for (let block = Math.floor(offset / BLOCK); block * BLOCK < end; block++) loads.push(load(node, block));
  await Promise.all(loads);
  // Reads are mostly sequential: start on the next block while the game works.
  const next = Math.floor(end / BLOCK);
  if (next * BLOCK < node.size) load(node, next).catch(() => {});
  return 0;
}
export const maiko_fs_fetch = new Suspending(fetchBlocks);

export const maiko_fs_write = (handle, offset, pointer, length) => {
  const open = state.handles.get(handle);
  if (!open?.node.data || userPath(open.path) === null) return E.ACCES;
  const node = open.node;
  grow(node, offset + length);
  node.data.set(bytes(pointer, length), offset);
  node.length = Math.max(node.length, offset + length);
  node.modified = Date.now();
  changed(open.path);
  return length;
};

export const maiko_fs_set_len = (handle, length) => {
  const open = state.handles.get(handle);
  if (!open?.node.data || userPath(open.path) === null) return E.ACCES;
  resize(open.node, length);
  changed(open.path);
  return 0;
};

export const maiko_fs_flush = () => 0;

export const maiko_fs_mkdir = (pointer, length) => {
  const path = text(pointer, length);
  if (lookup(path)) return E.EXIST;
  if (userPath(path) === null) return E.ACCES;
  const parent = lookup(parentOf(path));
  if (!parent || parent.kind !== DIRECTORY) return E.NOENT;
  parent.children.set(nameOf(path), new Node(DIRECTORY));
  changed(path);
  return 0;
};

export const maiko_fs_remove = (pointer, length) => {
  const path = text(pointer, length);
  const node = lookup(path);
  if (!node) return E.NOENT;
  if (userPath(path) === null) return E.ACCES;
  if (node.kind === DIRECTORY && node.children.size) return E.ACCES;
  lookup(parentOf(path)).children.delete(nameOf(path));
  changed(path);
  return 0;
};

export const maiko_fs_rename = (from, fromLength, to, toLength, replace) => {
  const source = text(from, fromLength), target = text(to, toLength);
  const node = lookup(source);
  if (!node) return E.NOENT;
  if (userPath(source) === null || userPath(target) === null) return E.ACCES;
  if (lookup(target) && !replace) return E.EXIST;
  const parent = lookup(parentOf(target));
  if (!parent || parent.kind !== DIRECTORY) return E.NOENT;
  lookup(parentOf(source)).children.delete(nameOf(source));
  parent.children.set(nameOf(target), node);
  changed(source);
  changed(target);
  return 0;
};

// Waiting: the next display refresh, or the browser's next task.
const nextTask = () => new Promise(resolve => {
  const channel = new MessageChannel();
  channel.port1.onmessage = () => resolve();
  channel.port2.postMessage(0);
});
/** How often the game waited for a frame or a task and for data, for diagnostics. */
export const counters = { frames: 0, tasks: 0, fetches: 0, running: 0, waiting: 0 };
let resumed = performance.now();
export const maiko_wait = new Suspending(async frame => {
  const start = performance.now();
  counters.running += start - resumed;
  counters[frame ? 'frames' : 'tasks']++;
  await (frame ? new Promise(resolve => requestAnimationFrame(() => resolve())) : nextTask());
  resumed = performance.now();
  counters.waiting += resumed - start;
});

// Diagnostics, clock and exit.
export const listeners = { log: () => {}, exit: () => {} };
export const maiko_log = (pointer, length, error) => {
  const line = text(pointer, length).trimEnd();
  (error ? console.error : console.log)(line);
  listeners.log(line, Boolean(error));
};

export const maiko_local_time = out => {
  const now = new Date();
  new Uint32Array(memory.buffer, out, 4).set([now.getHours(), now.getMinutes(), now.getSeconds(), Math.floor(now.getMilliseconds() / 10)]);
};

export const maiko_local_date = (milliseconds, out) => {
  const date = new Date(milliseconds);
  new Uint32Array(memory.buffer, out, 6).set([date.getFullYear(), date.getMonth() + 1, date.getDate(), date.getHours(), date.getMinutes(), date.getSeconds()]);
};

export const maiko_exit = code => listeners.exit(code);

export const options = { args: [] };
export const maiko_args = (out, capacity) => {
  const encoded = encoder.encode(options.args.join('\0'));
  if (encoded.length <= capacity) bytes(out, encoded.length).set(encoded);
  return encoded.length;
};
