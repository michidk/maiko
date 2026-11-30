import { expect, test } from 'bun:test';
import { arrange } from './play.js';

const file = path => Object.assign(new File([''], path.split('/').pop()), { webkitRelativePath: path });

test('the game folder is the one with RGFX.EXE nearest the chosen folder', () => {
  const arranged = arrange([file('GOG/game.gog'), file('GOG/Redguard/backup/RGFX.EXE'), file('GOG/Redguard/rgfx.exe')]);
  expect(arranged.game).toBe('/install/GOG/Redguard');
  expect(arranged.entries.map(entry => entry.path)).toContain('GOG/game.gog');
  expect(arrange([file('Redguard/RGFX.EXE')]).game).toBe('/install/Redguard');
});

test('a folder without RGFX.EXE is refused', () => {
  expect(arrange([file('Steam/RG.EXE')])).toBeNull();
});
