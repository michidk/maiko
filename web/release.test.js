import { expect, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pinReleaseLink } from './release.js';

const workflow = readFileSync(new URL('../.github/workflows/release.yml', import.meta.url), 'utf8');
const page = readFileSync(new URL('./index.html', import.meta.url), 'utf8');

test('the real page pins its release link without losing the build-tools guidance', async () => {
  const html = await pinReleaseLink(page, 'v1.1.6');
  expect(html).toContain('href="https://github.com/michidk/maiko/releases/tag/v1.1.6"');
  expect(html).toContain('Release build tools (v1.1.6)</a>');
  expect(html).not.toContain('releases/latest');
  expect(html).toContain('runtime kits on GitHub are only partial build inputs');
});

test('release pinning does not depend on the link label or alter other links', async () => {
  const html = await pinReleaseLink(page.replace('Release build tools', 'Download build tools'), 'v2.0.0');
  expect(html).toContain('Download build tools (v2.0.0)</a>');
  expect(html).toContain('href="https://github.com/michidk/maiko">GitHub</a>');
});

test('missing or duplicate release links still fail the website build', async () => {
  await expect(pinReleaseLink(page.replace('class="release"', 'class="other"'), 'v1.1.6')).rejects.toThrow('one release build-tools link');
  await expect(pinReleaseLink(page + page, 'v1.1.6')).rejects.toThrow('one release build-tools link');
});

test('release notes put playable-package guidance before the changelog', () => {
  const script = workflow.match(/      - name: Add download guidance before the changelog\n        run: \|\n([\s\S]*?)(?=      - name:)/)?.[1];
  expect(script).toBeDefined();
  const directory = mkdtempSync(join(tmpdir(), 'maiko-release-'));
  try {
    writeFileSync(join(directory, 'release-notes.md'), '### Bug Fixes\n\n- Original changelog\n');
    const result = Bun.spawnSync(['bash', '-eu', '-c', script.replace(/^          /gm, '')], { cwd: directory });
    expect(result.exitCode).toBe(0);
    const notes = readFileSync(join(directory, 'release-notes.md'), 'utf8');
    expect(notes.startsWith('## Want to play Redguard?')).toBe(true);
    expect(notes).toContain('https://michidk.github.io/maiko/');
    expect(notes).toContain('not ready-to-play game packages');
    expect(notes).toContain('maiko-windows.zip');
    expect(notes).toContain('maiko-builder-windows-x86_64.tar.gz');
    expect(notes).toContain('generated game executable is not included');
    expect(notes.endsWith('### Bug Fixes\n\n- Original changelog\n')).toBe(true);
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
});

test('release builder binaries and artifact collection use the renamed CLI', () => {
  expect(workflow).toContain('executable: maiko-builder\n');
  expect(workflow).toContain('executable: maiko-builder.exe\n');
  expect(workflow).toContain('--bin maiko-builder --release');
  expect(workflow).toContain('"maiko-builder-$PLATFORM.tar.gz"');
  expect(workflow).toContain('name: builder-${{ matrix.platform }}');
  expect(workflow).toContain('pattern: builder-*');
  expect(workflow).toContain('cp README.md release/README.md');
  expect(workflow).not.toContain('--bin maiko-patcher');
  expect(workflow).not.toContain('pattern: patcher-*');
});
