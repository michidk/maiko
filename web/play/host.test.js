import { expect, test } from 'bun:test';
import * as host from './host.js';

const memory = new WebAssembly.Memory({ initial: 2 });
const encoder = new TextEncoder();
const bytes = () => new Uint8Array(memory.buffer);
let next = 1024;
/** Copies `text` into memory and returns [pointer, length]. */
function put(text) {
  const data = encoder.encode(text);
  const pointer = next;
  bytes().set(data, pointer);
  next += data.length + 8 - (data.length % 8);
  return [pointer, data.length];
}
const read = (pointer, length) => new TextDecoder().decode(bytes().slice(pointer, pointer + length));
const open = (path, flags = 0) => host.maiko_fs_open(...put(path), flags);
const stat = path => {
  const out = 8192;
  const status = host.maiko_fs_stat(...put(path), out);
  return status < 0 ? status : Array.from(new Float64Array(memory.buffer, out, 3));
};

function mounted() {
  host.mount([
    { path: 'GOG/Redguard/RGFX.EXE', file: new File([new Uint8Array(3 << 20).fill(7)], 'RGFX.EXE', { lastModified: 1000 }) },
    { path: 'GOG/Redguard/SYSTEM.INI', file: new File(['[screen]'], 'SYSTEM.INI') },
    { path: 'GOG/game.gog', file: new File(['disc'], 'game.gog') },
  ], [['SYSTEM.INI', encoder.encode('[saved]')], ['SAVEGAME/SAVEGAME.001/SAVEGAME.SAV', encoder.encode('slot')]], '/install/GOG/Redguard');
  host.attach(memory, null);
}

test('native and browser storage agree on writable paths', async () => {
  const cases = await Bun.file(new URL('../../tests/storage-paths.tsv', import.meta.url)).text();
  for (const line of cases.trimEnd().split('\n')) {
    const [action, path] = line.split('\t');
    expect(host.writable(path), path).toBe(action === 'allow');
  }
});

test('native and browser storage agree on file operations', async () => {
  host.mount([{ path: 'Game/RGFX.EXE', file: new File(['game'], 'RGFX.EXE') }], [], '/install/Game');
  host.attach(memory, null);
  const at = path => put(`/install/Game/${path}`);
  // The DOS error the runtime's dos_error gives each status (files.rs).
  const dos = status => (status >= 0 ? 0 : status === -2 ? 2 : status === -20 ? 3 : 5);
  const out = 32000;
  const file = (path, flags, use) => {
    const handle = open(`/install/Game/${path}`, flags);
    if (handle < 0) return handle;
    const status = use(handle);
    host.maiko_fs_close(handle);
    return status;
  };
  const run = (op, path, argument) => {
    switch (op) {
      case 'mkdir': return [host.maiko_fs_mkdir(...at(path))];
      case 'rmdir': case 'remove': return [host.maiko_fs_remove(...at(path))];
      case 'rename': return [host.maiko_fs_rename(...at(path), ...at(argument), 0)];
      case 'write': return [file(path, 1 | 2 | 8, handle => host.maiko_fs_write(handle, 0, ...put(argument)))];
      case 'open': return [file(path, 1, () => 0)];
      case 'setlen': return [file(path, 1, handle => host.maiko_fs_set_len(handle, Number(argument)))];
      case 'read': {
        let content;
        const status = file(path, 0, handle => { content = read(out, host.maiko_fs_read(handle, 0, out, 64)); return 0; });
        return [status, content];
      }
    }
    throw new Error(`unknown operation: ${op}`);
  };
  const cases = await Bun.file(new URL('../../tests/storage-operations.tsv', import.meta.url)).text();
  for (const line of cases.trimEnd().split('\n').filter(line => !line.startsWith('#'))) {
    const [op, path, raw, expected] = line.split('\t');
    const argument = raw.replaceAll('\\0', '\0');
    const [status, content] = run(op, path, argument);
    expect(String(dos(status)), line).toBe(expected);
    if (op === 'read' && status >= 0) expect(content, line).toBe(argument);
  }
});

test('the game may write only its own files in its folder', () => {
  for (const name of ['SYSTEM.INI', 'logbook.txt', 'SAVEGAME', 'SaveGame/SAVEGAME.001/SAVEGAME.SAV', 'MAPS/ISLAND.TSG']) expect(host.writable(name)).toBe(true);
  for (const name of ['RGFX.EXE', 'fxart/menu.ini', 'MAPS/ISLAND.RGM', 'MAPS/x/Y.TSG', '../SYSTEM.INI']) expect(host.writable(name)).toBe(false);
});

test('the chosen folder is listed and described', () => {
  mounted();
  expect(stat('/install/GOG/Redguard/RGFX.EXE')).toEqual([1, 3 << 20, 1000]);
  expect(stat('/install/GOG')[0]).toBe(2);
  expect(stat('/install/GOG/missing')).toBe(-2);
  const out = 16384;
  const length = host.maiko_fs_list(...put('/install/GOG'), out, 4096);
  expect(read(out, length).split('\0').sort()).toEqual(['Redguard', 'game.gog']);
  expect(host.maiko_fs_list(...put('/install/GOG'), out, 2)).toBe(length);
});

test('the player\'s files are read after their blocks are loaded', async () => {
  mounted();
  const handle = open('/install/GOG/Redguard/RGFX.EXE');
  expect(handle).toBeGreaterThan(0);
  const out = 20000;
  const at = (2 << 20) - 2;
  expect(host.maiko_fs_read(handle, at, out, 4)).toBe(-11);
  await host.fetchBlocks(handle, at, 4);
  expect(host.maiko_fs_read(handle, at, out, 4)).toBe(4);
  expect(Array.from(bytes().slice(out, out + 4))).toEqual([7, 7, 7, 7]);
  // The next block is fetched ahead; the first one was never asked for.
  expect(host.maiko_fs_read(handle, 0, out, 8)).toBe(-11);
  await host.fetchBlocks(handle, 0, 1);
  expect(host.maiko_fs_read(handle, (3 << 20) - 1, out, 8)).toBe(1);
  host.maiko_fs_close(handle);
});

test('saved copies replace the installation\'s and new saves are kept in memory', () => {
  mounted();
  const ini = open('/install/GOG/Redguard/SYSTEM.INI');
  const out = 24000;
  expect(read(out, host.maiko_fs_read(ini, 0, out, 64))).toBe('[saved]');
  expect(open('/install/GOG/Redguard/RGFX.EXE', 1)).toBe(-13);
  expect(open('/install/GOG/game.gog', 1 | 2)).toBe(-13);
  const save = open('/install/GOG/Redguard/SAVEGAME/SAVEGAME.002', 0);
  expect(save).toBe(-2);
  expect(host.maiko_fs_mkdir(...put('/install/GOG/Redguard/SAVEGAME/SAVEGAME.002'))).toBe(0);
  const file = open('/install/GOG/Redguard/SAVEGAME/SAVEGAME.002/SAVEGAME.SAV', 1 | 2 | 8);
  const [pointer, length] = put('cyrus');
  expect(host.maiko_fs_write(file, 0, pointer, length)).toBe(5);
  expect(host.maiko_fs_set_len(file, 3)).toBe(0);
  expect(read(out, host.maiko_fs_read(file, 0, out, 64))).toBe('cyr');
  expect(host.maiko_fs_rename(...put('/install/GOG/Redguard/SAVEGAME/SAVEGAME.002/SAVEGAME.SAV'), ...put('/install/GOG/Redguard/SAVEGAME/SAVEGAME.001/SAVEGAME.SAV'), 0)).toBe(-17);
  expect(host.maiko_fs_rename(...put('/install/GOG/Redguard/RGFX.EXE'), ...put('/install/GOG/Redguard/SAVEGAME/X'), 1)).toBe(-13);
  expect(host.maiko_fs_remove(...put('/install/GOG/Redguard/SAVEGAME/SAVEGAME.002'))).toBe(-13);
  expect(host.maiko_fs_remove(...put('/install/GOG/Redguard/SAVEGAME/SAVEGAME.002/SAVEGAME.SAV'))).toBe(0);
  expect(host.maiko_fs_remove(...put('/install/GOG/Redguard/SAVEGAME/SAVEGAME.002'))).toBe(0);
});

test('the command line is passed NUL-separated', () => {
  host.options.args = ['--game-dir', '/install/GOG/Redguard'];
  const out = 28000;
  const length = host.maiko_args(out, 64);
  expect(read(out, length)).toBe('--game-dir\0/install/GOG/Redguard');
  expect(host.maiko_args(out, 4)).toBe(length);
});
