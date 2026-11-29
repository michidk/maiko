import { expect, test } from 'bun:test';
import { initializeBuilder } from './builder.js';

test('reports builder download and initialization before executable validation', async () => {
  const original = globalThis.fetch;
  const bytes = new Uint8Array(2 * 1024 * 1024 + 17).fill(7);
  const stages = [];
  let initialized;
  globalThis.fetch = async () => new Response(new ReadableStream({
    start(controller) {
      controller.enqueue(bytes.subarray(0, 1024 * 1024));
      controller.enqueue(bytes.subarray(1024 * 1024));
      controller.close();
    },
  }), { headers: { 'content-length': String(bytes.length) } });
  try {
    await initializeBuilder(async input => { initialized = input.module_or_path; }, '/builder.wasm', message => stages.push(message));
    expect(initialized).toEqual(bytes);
    expect(stages[0]).toBe('Downloading the browser builder…');
    expect(stages).toContain('Downloading the browser builder… 1.0 of 2.0 MiB');
    expect(stages.at(-1)).toBe('Initializing the browser builder…');
  } finally { globalThis.fetch = original; }
});

test('a stalled builder request fails and aborts instead of waiting indefinitely', async () => {
  const original = globalThis.fetch;
  let signal;
  globalThis.fetch = async (_, options) => {
    signal = options.signal;
    return new Promise((_, reject) => signal.addEventListener('abort', () => reject(signal.reason)));
  };
  try {
    await expect(initializeBuilder(() => {}, '/builder.wasm', () => {}, 20)).rejects.toThrow('Downloading the browser builder stopped responding');
    expect(signal.aborted).toBe(true);
  } finally { globalThis.fetch = original; }
});

test('reports HTTP errors and initialization stalls at the correct stage', async () => {
  const original = globalThis.fetch;
  try {
    globalThis.fetch = async () => new Response('Not found', { status: 404 });
    await expect(initializeBuilder(() => {}, '/missing.wasm', () => {})).rejects.toThrow('HTTP 404');
    globalThis.fetch = async () => new Response(new Uint8Array([0]));
    await expect(initializeBuilder(() => new Promise(() => {}), '/builder.wasm', () => {}, 20)).rejects.toThrow('Initializing the browser builder stopped responding');
  } finally { globalThis.fetch = original; }
});
