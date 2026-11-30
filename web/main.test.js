import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';

for (const hasWebKit of [true, false]) {
test(`desktop builds and browser kit availability (${hasWebKit ? 'published' : 'unpublished'})`, async () => {
  const globals = ['document', 'navigator', 'window', 'Worker', 'fetch'].map(name => [name, Object.getOwnPropertyDescriptor(globalThis, name)]);
  let publishKit;
  const kits = new Promise(resolve => { publishKit = resolve; });
  const wasmDescriptors = ['Suspending', 'promising'].map(name => [name, Object.getOwnPropertyDescriptor(WebAssembly, name)]);
  class Element extends EventTarget {
    checked = false;
    hidden = false;
    disabled = false;
    files = [];
    textContent = "";
    scrollHeight = 100;
    scrollTop = 0;
    clientHeight = 100;
    classList = { toggle() {}, add() {}, remove() {} };
    attributes = new Map();
    open = false;
    setAttribute(name, value) { this.attributes.set(name, value); }
    getAttribute(name) { return this.attributes.get(name) ?? null; }
    removeAttribute(name) { this.attributes.delete(name); }
    focus() {}
    scrollIntoView() {}
    clicks = 0;
    click() { this.clicks++; }
  }
  const html = readFileSync(new URL('./index.html', import.meta.url), 'utf8');
  const ids = new Set([...html.matchAll(/id="([^"]+)"/g)].map(match => `#${match[1]}`));
  const elements = new Map();
  const element = key => {
    if (!elements.has(key)) elements.set(key, new Element());
    return elements.get(key);
  };
  const radios = ['windows', 'linux', 'macos', 'web'].map(value => Object.assign(new Element(), { value }));
  const document = {
    getElementById(id) { return ids.has(`#${id}`) ? element(`#${id}`) : null; },
    querySelector(selector) {
      if (selector === 'input[name="target"]:checked') return radios.find(input => input.checked);
      if (selector.startsWith('input[value=')) return radios.find(input => selector === `input[value="${input.value}"]`);
      return ids.has(selector) ? element(selector) : null;
    },
  };
  const workers = [];
  class Worker {
    constructor(url) { this.url = url; workers.push(this); }
    postMessage(data) { this.message = data; }
    terminate() { this.terminated = true; }
  }
  try {
    Object.defineProperties(globalThis, {
      document: { configurable: true, value: document },
      navigator: { configurable: true, value: { platform: 'MacIntel', userAgent: 'Macintosh', maxTouchPoints: 0 } },
      window: { configurable: true, value: new EventTarget() },
      Worker: { configurable: true, value: Worker },
      fetch: { configurable: true, value: () => kits },
    });
    await import(`./main.js?web-kit=${hasWebKit}`);
    expect(element('#detection').textContent).toBe('macOS selected automatically.');
    expect(element('#browser-build').hidden).toBe(false);
    expect(element('#browser-instructions').hidden).toBe(true);
    expect(element('#macos-instructions').hidden).toBe(false);
    expect(element('#executable').disabled).toBe(false);
    expect(element('#build').disabled).toBe(true);
    expect(element('#download').hidden).toBe(false);
    expect(element('#download').getAttribute('aria-disabled')).toBe('true');
    expect(element('#result-title').textContent).toBe('Download');
    expect(html.indexOf('id="log-panel"')).toBeLessThan(html.indexOf('id="result-step"'));
    let reads = 0;
    element('#executable').files = [{ size: 4, async arrayBuffer() { reads++; return new ArrayBuffer(4); } }];
    element('#executable').dispatchEvent(new Event('change'));
    expect(element('#build').disabled).toBe(false);
    element('#build').dispatchEvent(new Event('click'));
    await Promise.resolve();
    expect(reads).toBe(1);
    expect(workers[0].message.target).toBe('macos');
    expect(workers[0].message.input.byteLength).toBe(4);
    workers[0].onmessage({ data: { kind: 'progress', message: 'Optimizing the Mac engine…' } });
    expect(element('#log').textContent).toContain('Optimizing the Mac engine…');
    expect(element('#log-panel').hidden).toBe(false);
    expect(element('#log-panel').open).toBe(true);
    element('#log-panel').open = false;
    workers[0].onmessage({ data: { kind: 'progress', message: 'Linking the Mac engine…' } });
    expect(element('#log-panel').open).toBe(false);
    expect(element('#cancel').hidden).toBe(false);
    expect(element('#executable').disabled).toBe(true);
    element('#cancel').dispatchEvent(new Event('click'));
    expect(workers[0].terminated).toBe(true);
    expect(element('#status').textContent).toBe('Build cancelled.');
    element('#build').dispatchEvent(new Event('click'));
    await Promise.resolve();
    workers[1].onmessage({ data: { kind: 'complete', buffer: new ArrayBuffer(4) } });
    expect(element('#download').hidden).toBe(false);
    expect(element('#download').download).toBe('maiko-macos.zip');
    expect(element('#download').clicks).toBe(1);
    expect(element('#download').getAttribute('aria-disabled')).toBe('false');
    expect(element('#result-title').textContent).toBe('Download');
    expect(element('#log-panel').open).toBe(false);
    expect(element('#status').textContent).toContain('Your package is ready.');
    for (const radio of radios) radio.checked = radio.value === 'windows';
    element('#platforms').dispatchEvent(new Event('change'));
    expect(element('#download').hidden).toBe(false);
    expect(element('#download').getAttribute('aria-disabled')).toBe('true');
    expect(element('#result-step').getAttribute('aria-disabled')).toBe('true');
    expect(element('#macos-instructions').hidden).toBe(true);
    expect(element('#browser-instructions').hidden).toBe(false);
    expect(element('#build').disabled).toBe(false);
    for (const radio of radios) radio.checked = radio.value === 'web';
    element('#platforms').dispatchEvent(new Event('change'));
    expect(element('#folderzone').hidden).toBe(false);
    expect(element('#runtime-description').textContent).toBe('in your browser.');
    expect(element('#runtime-label').textContent).toBe('Browser');
    expect(element('#intro-privacy').textContent).toContain('game files');
    expect(element('#native-storage').hidden).toBe(true);
    expect(element('#web-instructions').hidden).toBe(false);
    expect(element('#file-title').textContent).toBe('Choose your Redguard folder');
    expect(element('#dropzone').hidden).toBe(true);
    expect(element('#browser-instructions').hidden).toBe(true);
    expect(element('#build').disabled).toBe(true);
    expect(element('#web-support').textContent).toContain('WebGPU');
    navigator.gpu = {};
    navigator.storage = { getDirectory() {} };
    Object.defineProperties(WebAssembly, {
      Suspending: { configurable: true, value: function() {} },
      promising: { configurable: true, value: function() {} },
    });
    element('#game-folder').files = [Object.assign(new File([''], 'RG.EXE'), { webkitRelativePath: 'Steam/RG.EXE' })];
    element('#game-folder').dispatchEvent(new Event('change'));
    expect(element('#status').textContent).toContain('no RGFX.EXE');
    expect(element('#build').disabled).toBe(true);
    element('#game-folder').files = [
      Object.assign(new File(['old'], 'RGFX.EXE'), { webkitRelativePath: 'GOG/Redguard/backup/RGFX.EXE' }),
      Object.assign(new File(['game'], 'RGFX.EXE'), { webkitRelativePath: 'GOG/Redguard/RGFX.EXE' }),
    ];
    element('#game-folder').dispatchEvent(new Event('change'));
    expect(element('#build').disabled).toBe(true);
    expect(element('#file-title').textContent).toBe('Redguard folder selected');
    expect(element('#file-help').textContent).toContain('Found GOG/Redguard/RGFX.EXE.');
    expect(element('#file-help').textContent).toContain('read the game data from your selected folder');
    expect(element('#web-support').textContent).toContain('Checking browser build tools');
    publishKit(Response.json(hasWebKit ? { web: { sha256: 'a'.repeat(64) } } : {}));
    await Bun.sleep(0);
    if (!hasWebKit) {
      expect(element('#build').disabled).toBe(true);
      expect(element('#web-support').textContent).toContain('compiler kit is still being prepared');
      expect(element('#status').textContent).toBe('');
      element('#build').dispatchEvent(new Event('click'));
      await Bun.sleep(0);
      expect(workers.length).toBe(2);
      return;
    }
    expect(element('#build').disabled).toBe(false);
    expect(element('#build').textContent).toBe('Build browser game');
    element('#build').dispatchEvent(new Event('click'));
    await Bun.sleep(0);
    expect(workers[2].message.target).toBe('web');
    expect(new TextDecoder().decode(workers[2].message.input)).toBe('game');
    workers[2].onmessage({ data: { kind: 'web-complete', files: { 'maiko.js': new Uint8Array(), 'maiko_bg.wasm': new Uint8Array() } } });
    expect(element('#play').hidden).toBe(false);
    expect(element('#download').hidden).toBe(true);
    expect(element('#build').hidden).toBe(false);
    expect(element('#play').disabled).toBe(false);
    expect(element('#result-title').textContent).toBe('Play');
    expect(element('#result-step').getAttribute('aria-disabled')).toBe('false');
    expect(element('#log-panel').open).toBe(false);
    expect(element('#status').textContent).toContain('Click Play Redguard');
    element('#v5-fixes').checked = true;
    element('#v5-fixes').dispatchEvent(new Event('change'));
    expect(element('#play').hidden).toBe(false);
    expect(element('#play').disabled).toBe(true);
    expect(element('#result-step').getAttribute('aria-disabled')).toBe('true');
    expect(element('#build').hidden).toBe(false);
    expect(element('#build').disabled).toBe(false);
    for (const radio of radios) radio.checked = radio.value === 'windows';
    element('#platforms').dispatchEvent(new Event('change'));
    expect(element('#play').hidden).toBe(true);
    expect(element('#build').hidden).toBe(false);
    expect(element('#build').textContent).toBe('Build package');
    expect(element('#runtime-label').textContent).toBe('Native');
    expect(element('#runtime-description').textContent).toContain('natively');
    expect(element('#web-instructions').hidden).toBe(true);
    expect(element('#native-storage').hidden).toBe(false);
    expect(element('#file-title').textContent).toBe('Add your original RGFX.EXE');
    element('#build').dispatchEvent(new Event('click'));
    await Bun.sleep(0);
    workers[3].onerror({ message: '' });
    expect(workers[3].terminated).toBe(true);
    expect(element('#status').textContent).toBe('Build failed.');
    expect(element('#log-panel').open).toBe(true);
    expect(element('#result-step').getAttribute('aria-disabled')).toBe('true');
    expect(element('#log').textContent).toContain('could not load or run its build tools');
    expect(element('#log').textContent).not.toContain('reload the page');
    expect(element('#build').disabled).toBe(false);
    element('#build').dispatchEvent(new Event('click'));
    await Bun.sleep(0);
    workers[3].onerror({ message: 'A stale worker error' });
    expect(workers[4].terminated).toBeUndefined();
    workers[4].onerror({ message: 'Compiler module failed' });
    expect(element('#log').textContent).toContain('Compiler module failed');
  } finally {
    for (const [name, descriptor] of wasmDescriptors) {
      if (descriptor) Object.defineProperty(WebAssembly, name, descriptor);
      else delete WebAssembly[name];
    }
    for (const [name, descriptor] of globals) {
      if (descriptor) Object.defineProperty(globalThis, name, descriptor);
      else delete globalThis[name];
    }
  }
});
}
