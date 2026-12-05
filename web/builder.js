// Request bounded ranges so a dropped connection retries only the current part.
// Servers without range support may return the whole file with status 200.
export async function downloadAsset(url, label, stage, { timeoutMs = 60000, attempts = 3, chunkSize = 4 * 1024 * 1024 } = {}) {
  const parts = [];
  let received = 0;
  let total;
  let useRanges = true;
  stage(`${label}…`);
  while (total === undefined || received < total) {
    let part;
    for (let attempt = 1; attempt <= attempts; attempt++) {
      const controller = new AbortController();
      let timer;
      let rejectTimeout;
      const timeout = new Promise((_, reject) => { rejectTimeout = reject; });
      const reset = () => {
        clearTimeout(timer);
        timer = setTimeout(() => {
          rejectTimeout(new Error('The download stopped responding'));
          controller.abort();
        }, timeoutMs);
      };
      reset();
      try {
        part = await Promise.race([timeout, (async () => {
          const response = await fetch(url, {
            cache: 'no-cache', signal: controller.signal,
            headers: useRanges ? { Range: `bytes=${received}-${received + chunkSize - 1}` } : {},
          });
          if (!response.ok) throw Object.assign(new Error(`HTTP ${response.status}`), { retryable: response.status >= 500 || response.status === 408 || response.status === 429 });
          const range = response.headers.get('content-range')?.match(/^bytes (\d+)-(\d+)\/(\d+)$/);
          const ranged = response.status === 206;
          const encoded = response.headers.get('content-encoding');
          // Range offsets describe the encoded representation, but Fetch exposes decoded bytes.
          // Restart without Range so compressed responses never use decoded offsets to resume.
          if (ranged && encoded && encoded !== 'identity') {
            if (!useRanges) throw Object.assign(new Error('The server returned a compressed partial response to a full-file request'), { retryable: false });
            controller.abort();
            return { restartWithoutRange: true };
          }
          if (ranged && (!range || Number(range[1]) !== received || Number(range[2]) < received || Number(range[2]) >= Number(range[3]) || (total !== undefined && Number(range[3]) !== total))) {
            throw Object.assign(new Error('Invalid download range'), { retryable: false });
          }
          // Fetch exposes decoded bytes, while Content-Length may describe gzip/br bytes.
          const size = ranged ? Number(range[2]) - received + 1 : (!encoded || encoded === 'identity') ? Number(response.headers.get('content-length')) : 0;
          const expected = ranged ? Number(range[3]) : size;
          const reader = response.body.getReader();
          const chunks = [];
          let loaded = 0;
          let reported = 0;
          try {
            while (true) {
              const { done, value } = await reader.read();
              if (done) break;
              reset();
              chunks.push(value);
              loaded += value.length;
              if (loaded - reported >= 1024 * 1024) {
                const count = (ranged ? received : 0) + loaded;
                stage(`${label}… ${(count / 1024 / 1024).toFixed(1)}${expected > 0 ? ` of ${(expected / 1024 / 1024).toFixed(1)}` : ''} MiB${expected > 0 ? ` (${Math.min(99, Math.round(count / expected * 100))}%)` : ''}`);
                reported = loaded;
              }
            }
          } finally { reader.releaseLock(); }
          if (size > 0 && loaded !== size) throw new Error('The download ended before all bytes arrived');
          if (ranged && !loaded) throw new Error('The server returned an empty download range');
          const bytes = new Uint8Array(loaded);
          let offset = 0;
          for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.length; }
          return { bytes, ranged, total: ranged ? expected : loaded };
        })()]);
        break;
      } catch (error) {
        controller.abort();
        const detail = error instanceof Error ? error.message : String(error);
        if (error?.retryable === false || attempt === attempts) {
          throw new Error(`${label} failed (${url}): ${detail}. Try Build again. If it repeats, copy this log when reporting it.`);
        }
        stage(`${label}: connection interrupted; retrying part at ${(received / 1024 / 1024).toFixed(1)} MiB (${attempt + 1}/${attempts})…`);
        await new Promise(resolve => setTimeout(resolve, attempt * 500));
      } finally { clearTimeout(timer); }
    }
    if (part.restartWithoutRange) {
      useRanges = false;
      parts.length = 0;
      received = 0;
      total = undefined;
      continue;
    }
    if (!part.ranged) { parts.length = 0; received = 0; }
    parts.push(part.bytes);
    received += part.bytes.length;
    total = part.total;
  }
  const bytes = new Uint8Array(received);
  let offset = 0;
  for (const part of parts) { bytes.set(part, offset); offset += part.length; }
  if (received >= 1024 * 1024) stage(`${label}… ${(received / 1024 / 1024).toFixed(1)} of ${(received / 1024 / 1024).toFixed(1)} MiB (100%)`);
  return bytes;
}

export async function initializeBuilder(initialize, url, stage, timeoutMs = 60000) {
  const bytes = await downloadAsset(url, 'Downloading the browser builder', stage, { timeoutMs });
  stage('Initializing the browser builder…');
  let timer;
  try {
    await Promise.race([
      initialize({ module_or_path: bytes }),
      new Promise((_, reject) => {
        timer = setTimeout(() => reject(new Error('Initializing the browser builder stopped responding. Try Build again. If it repeats, copy the build log when reporting it.')), timeoutMs);
      }),
    ]);
  } finally { clearTimeout(timer); }
}
