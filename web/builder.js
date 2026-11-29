// Keep network waits distinct from executable validation. A stalled download must
// report which step failed, even when fetch never receives response headers.
export async function initializeBuilder(initialize, url, stage, timeoutMs = 60000) {
  const controller = new AbortController();
  let timer;
  let phase = 'Downloading the browser builder';
  let rejectTimeout;
  const timeout = new Promise((_, reject) => { rejectTimeout = reject; });
  const reset = () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      rejectTimeout(new Error(`${phase} stopped responding. Try Build again. If it repeats, copy the build log when reporting it.`));
      controller.abort();
    }, timeoutMs);
  };
  reset();
  try {
    await Promise.race([timeout, (async () => {
      stage(`${phase}…`);
      const response = await fetch(url, { signal: controller.signal });
      if (!response.ok) throw new Error(`The browser builder download failed (HTTP ${response.status}). Try Build again.`);
      const total = Number(response.headers.get('content-length'));
      const reader = response.body.getReader();
      const chunks = [];
      let received = 0;
      let reported = 0;
      try {
        while (true) {
          const { done, value } = await reader.read();
          if (done) break;
          reset();
          chunks.push(value);
          received += value.length;
          if (received - reported >= 1024 * 1024) {
            const size = `${(received / 1024 / 1024).toFixed(1)}${total > 0 ? ` of ${(total / 1024 / 1024).toFixed(1)}` : ''} MiB`;
            stage(`${phase}… ${size}`);
            reported = received;
          }
        }
      } finally { reader.releaseLock(); }
      const bytes = new Uint8Array(received);
      let offset = 0;
      for (const chunk of chunks) { bytes.set(chunk, offset); offset += chunk.length; }
      phase = 'Initializing the browser builder';
      stage(`${phase}…`);
      reset();
      await initialize({ module_or_path: bytes });
    })()]);
  } finally { clearTimeout(timer); }
}
