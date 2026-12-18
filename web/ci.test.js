import { expect, test } from 'bun:test';
import { readFileSync, readdirSync } from 'node:fs';

const read = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');

test('CI installs targets for the compiler selected by the repository', () => {
  const channel = read('rust-toolchain.toml').match(/^channel = "([^"]+)"/m)[1];
  for (const name of readdirSync(new URL('../.github/workflows/', import.meta.url))) {
    const source = read('.github/workflows/' + name);
    for (const [, version] of source.matchAll(/toolchain: ['"]([^'"]+)['"]/g)) {
      expect(version, name).toBe(channel);
    }
  }
  expect(read('.github/workflows/ci.yml')).toContain('targets: wasm32-unknown-unknown');
});

test('Renovate keeps exact WebAssembly dependencies in one update', () => {
  const source = read('.github/renovate.json5');
  const config = JSON.parse(source);
  const family = config.packageRules.find(rule => rule.groupSlug === 'webassembly-bindings');
  for (const dependency of ['wasm-bindgen', 'wasm-bindgen-cli-support', 'wasm-bindgen-cli', 'wasm-bindgen-futures', 'js-sys', 'web-sys']) {
    expect(family.matchPackageNames).toContain(dependency);
  }
  expect(config.ignoreTests).toBe(false);
  expect(config.packageRules.find(rule => rule.groupSlug === 'rust-toolchain').automerge).toBe(false);
});

test('PR title validation runs without the restricted privileged event', () => {
  const workflow = read('.github/workflows/pr-title.yml');
  expect(workflow).toContain('  pull_request:');
  expect(workflow).not.toContain('pull_request_target:');
  expect(workflow).not.toContain('statuses: write');
  expect(workflow).toContain('PR_TITLE: ${{ github.event.pull_request.title }}');
});
