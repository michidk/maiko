import { expect, test } from 'bun:test';
import { initializeBuilder, downloadAsset } from './builder.js';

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
    expect(stages).toContain('Downloading the browser builder… 1.0 of 2.0 MiB (50%)');
    expect(stages.at(-2)).toBe('Downloading the browser builder… 2.0 of 2.0 MiB (100%)');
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
    await expect(initializeBuilder(() => {}, '/builder.wasm', () => {}, 20)).rejects.toThrow('The download stopped responding');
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

test('a dropped range retries the current part and preserves completed parts', async () => {
  const original = globalThis.fetch;
  const bytes = new TextEncoder().encode('0123456789');
  const requests = [];
  const stages = [];
  let dropped = false;
  globalThis.fetch = async (_, { headers }) => {
    const range = headers.Range;
    requests.push(range);
    const [, begin, end] = range.match(/bytes=(\d+)-(\d+)/).map(Number);
    const last = Math.min(end, bytes.length - 1);
    const content = bytes.slice(begin, last + 1);
    const body = begin === 4 && !dropped ? new ReadableStream({
      start(controller) { dropped = true; controller.enqueue(content.slice(0, 2)); },
      pull(controller) { controller.error(new TypeError('Failed to fetch')); },
    }) : content;
    return new Response(body, { status: 206, headers: { 'content-range': `bytes ${begin}-${last}/${bytes.length}` } });
  };
  try {
    const result = await downloadAsset('/kits/web.zip', 'Downloading web tools', message => stages.push(message), { chunkSize: 4 });
    expect(result).toEqual(bytes);
    expect(requests).toEqual(['bytes=0-3', 'bytes=4-7', 'bytes=4-7', 'bytes=8-11']);
    expect(stages.some(message => message.includes('retrying part'))).toBe(true);
  } finally { globalThis.fetch = original; }
});

test('a server ignoring Range returns one complete file without duplicated bytes', async () => {
  const original = globalThis.fetch;
  const bytes = new TextEncoder().encode('0123456789');
  let requests = 0;
  globalThis.fetch = async () => ++requests === 1
    ? new Response(bytes.slice(0, 4), { status: 206, headers: { 'content-range': 'bytes 0-3/10' } })
    : new Response(bytes);
  try {
    expect(await downloadAsset('/kit.zip', 'Tools', () => {}, { chunkSize: 4 })).toEqual(bytes);
    expect(requests).toBe(2);
  } finally { globalThis.fetch = original; }
});

test('persistent network failures identify the resource and stop after three attempts', async () => {
  const original = globalThis.fetch;
  let requests = 0;
  globalThis.fetch = async () => { requests++; throw new TypeError('Failed to fetch'); };
  try {
    await expect(downloadAsset('./kits/web.zip', 'Downloading web tools', () => {})).rejects.toThrow('Downloading web tools failed (./kits/web.zip): Failed to fetch');
    expect(requests).toBe(3);
  } finally { globalThis.fetch = original; }
});

test('refuses an unexpected range offset instead of assembling corrupt tool bytes', async () => {
  const original = globalThis.fetch;
  let requests = 0;
  globalThis.fetch = async () => {
    requests++;
    return new Response(new Uint8Array([7]), { status: 206, headers: { 'content-range': 'bytes 1-1/2' } });
  };
  try {
    await expect(downloadAsset('/kit.zip', 'Tools', () => {})).rejects.toThrow('Invalid download range');
    expect(requests).toBe(1);
  } finally { globalThis.fetch = original; }
});

test('a compressed whole-file response uses decoded bytes rather than compressed Content-Length', async () => {
  const original = globalThis.fetch;
  const bytes = new TextEncoder().encode('decoded file contents');
  // Fetch has already decompressed the response stream seen by the downloader.
  globalThis.fetch = async () => new Response(bytes, { headers: { 'content-encoding': 'gzip', 'content-length': '10' } });
  try {
    expect(await downloadAsset('/kit.zip', 'Tools', () => {})).toEqual(bytes);
  } finally { globalThis.fetch = original; }
});

test('compressed range responses restart as full-file requests before comparing decoded sizes', async () => {
  const original = globalThis.fetch;
  const bytes = new TextEncoder().encode('{"web":{"sha256":"decoded runtime index"}}');
  const requests = [];
  globalThis.fetch = async (_, { headers }) => {
    requests.push(headers.Range);
    // As on Pages, Fetch exposes decoded JSON while range and length describe gzip bytes.
    return new Response(bytes, headers.Range
      ? { status: 206, headers: { 'content-encoding': 'gzip', 'content-length': '24', 'content-range': 'bytes 0-23/24' } }
      : { headers: { 'content-encoding': 'gzip', 'content-length': '24' } });
  };
  try {
    expect(await downloadAsset('/kits.json', 'Runtime index', () => {})).toEqual(bytes);
    expect(requests).toEqual(['bytes=0-4194303', undefined]);
  } finally { globalThis.fetch = original; }
});

test('compression appearing after a completed range restarts the whole file without mixing offsets', async () => {
  const original = globalThis.fetch;
  const bytes = new TextEncoder().encode('0123456789');
  const requests = [];
  globalThis.fetch = async (_, { headers }) => {
    requests.push(headers.Range);
    if (requests.length === 1) return new Response(bytes.slice(0, 4), { status: 206, headers: { 'content-range': 'bytes 0-3/10' } });
    if (headers.Range) return new Response(bytes.slice(4), { status: 206, headers: { 'content-encoding': 'gzip', 'content-range': 'bytes 4-7/12' } });
    return new Response(bytes);
  };
  try {
    expect(await downloadAsset('/kit.zip', 'Tools', () => {}, { chunkSize: 4 })).toEqual(bytes);
    expect(requests).toEqual(['bytes=0-3', 'bytes=4-7', undefined]);
  } finally { globalThis.fetch = original; }
});
