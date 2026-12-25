import { detectPlatform } from './platform.js';
import { STAMP_SIZE, versionStamp } from './stamp.js';
import { arrange, supported, start } from './play/play.js';

const file = document.querySelector('#executable');
const platforms = document.querySelector('#platforms');
const build = document.querySelector('#build');
const cancel = document.querySelector('#cancel');
const download = document.querySelector('#download');
const progress = document.querySelector('#progress');
const status = document.querySelector('#status');
const logPanel = document.querySelector('#log-panel');
const log = document.querySelector('#log');
const copyLog = document.querySelector('#copy-log');
const dropzone = document.querySelector('#dropzone');
const dzName = document.querySelector('#dz-name');
const dzDetail = document.querySelector('#dz-detail');
const v5Fixes = document.querySelector('#v5-fixes');
const v5Option = document.querySelector('#v5-option');
const v5Included = document.querySelector('#v5-included');
let worker = null;
let downloadUrl = null;
const selectedTarget = () => document.querySelector('input[name="target"]:checked')?.value;
const folder = document.querySelector('#game-folder');
const play = document.querySelector('#play');
let folderFiles = [];
let compiledGame = null;
let missingWeb = [];
let webKitReady = false;
let webKitStatus = 'Checking browser build tools…';
const chosenFile = () => selectedTarget() === 'web'
  ? arrange(folderFiles)?.executable
  : file.files?.[0];

const detected = detectPlatform(navigator.userAgentData?.platform ?? navigator.platform, navigator.userAgent, navigator.maxTouchPoints);
if (detected) document.querySelector(`input[value="${detected}"]`).checked = true;
document.querySelector('#detection').textContent = detected
  ? `${{ windows: 'Windows', linux: 'Linux', macos: 'macOS' }[detected]} selected automatically.`
  : 'Select your target system.';

function resetDownload() {
  if (downloadUrl) URL.revokeObjectURL(downloadUrl);
  downloadUrl = null;
  download.removeAttribute('href');
}
function controls() {
  const busy = worker !== null;
  const web = selectedTarget() === 'web';
  const chosen = chosenFile();
  document.querySelector('#runtime-description').textContent = web ? 'in your browser.' : 'natively on Windows, Linux and macOS.';
  document.querySelector('#intro-privacy').textContent = web
    ? 'Requires your own copy of Redguard. Your game files stay on this device.'
    : 'Requires your own copy of Redguard. Your executable stays on this device.';
  document.querySelector('#runtime-label').textContent = web ? 'Browser' : 'Native';
  document.querySelector('#runtime-detail').textContent = web ? 'Play in this tab using WebGPU. No installation needed.' : 'Runs as a normal program on your system. No DOSBox.';
  document.querySelector('#privacy-detail').textContent = web ? 'Build from your game folder on this device. Nothing is uploaded.' : 'Your RGFX.EXE is turned into the game right here in your browser. Nothing is uploaded.';
  document.querySelector('#original-detail').textContent = web ? 'Reads the original game data from your folder. Saves stay in this browser.' : 'The original menus, movies, music and saves, plus gamepad support.';
  document.querySelector('#builder-title').textContent = web ? 'Build and play in your browser' : 'Build your package';
  document.querySelector('#native-storage').hidden = web;
  document.querySelector('#web-instructions').hidden = !web;
  document.querySelector('#browser-instructions').hidden = web || selectedTarget() === 'macos';
  document.querySelector('#windows-instructions').hidden = selectedTarget() === 'linux';
  document.querySelector('#linux-instructions').hidden = selectedTarget() !== 'linux';
  document.querySelector('#macos-instructions').hidden = selectedTarget() !== 'macos';
  dropzone.hidden = web;
  document.querySelector('#folderzone').hidden = !web;
  document.querySelector('#web-requirements').hidden = !web;
  const webIssues = [
    !webKitReady ? webKitStatus : '',
    missingWeb.length ? `This browser lacks ${missingWeb.join(', ')}. Use a current desktop Chrome or Edge with graphics acceleration enabled.` : '',
  ].filter(Boolean);
  document.querySelector('#web-support').hidden = !web || !webIssues.length;
  document.querySelector('#web-support').textContent = webIssues.join(' ');
  document.querySelector('#file-title').textContent = web ? (chosen ? 'Redguard folder selected' : 'Choose your Redguard folder') : 'Add your original RGFX.EXE';
  document.querySelector('#file-help').textContent = web
    ? chosen
      ? `Found ${chosen.webkitRelativePath || chosen.name}. Maiko will build from this executable and read the game data from your selected folder. For music and movies, include game.gog and game.ins in your selection too. You can choose another folder below.`
      : 'Choose your GOG installation folder, including Redguard and the game.gog and game.ins files for music and movies. You can also choose a Redguard folder containing RGFX.EXE and the game data. Nothing is uploaded.'
    : 'It is in your Redguard installation folder. Maiko accepts the GOG and CD builds of this file and build 5.0 from the 1998 demo.';
  document.querySelector('#build-title').textContent = 'Build';
  document.querySelector('#result-title').textContent = web ? 'Play' : 'Download';
  const ready = !busy && (web ? compiledGame !== null : downloadUrl !== null);
  document.querySelector('#result-step').setAttribute('aria-disabled', String(!ready));
  download.hidden = web;
  download.setAttribute('aria-disabled', String(!ready));
  download.tabIndex = ready && !web ? 0 : -1;
  build.textContent = web ? 'Build' : 'Build package';
  build.hidden = false;
  play.hidden = !web;
  play.disabled = !ready;
  folder.disabled = busy;
  file.disabled = busy;
  v5Fixes.disabled = busy;
  platforms.disabled = busy;
  cancel.hidden = !busy;
  progress.hidden = !busy;
  build.disabled = busy || !chosen || !selectedTarget() || (web && (!webKitReady || missingWeb.length > 0));
}
fetch(new URL('./kits.json', import.meta.url), { cache: 'no-cache' })
  .then(async response => {
    if (!response.ok) throw new Error('Runtime index unavailable');
    const kits = await response.json();
    webKitReady = /^[a-f0-9]{64}$/.test(kits.web?.sha256 ?? '');
    webKitStatus = 'Browser play is not available on this site yet. Its compiler kit is still being prepared.';
  })
  .catch(() => { webKitStatus = 'Browser build tools are unavailable. Try again later.'; })
  .finally(() => { if (selectedTarget() === 'web') changed(); else controls(); });
function stop() { worker?.terminate(); worker = null; controls(); }
// The log keeps every progress line and any error so that it can be copied and shared whole.
// It follows the newest line unless the reader has scrolled up to look at something earlier.
function logLine(text) {
  const following = log.scrollHeight - log.scrollTop - log.clientHeight < 24;
  log.textContent += (log.textContent ? '\n' : '') + text;
  if (logPanel.hidden) logPanel.open = true;
  logPanel.hidden = false;
  if (following) log.scrollTop = log.scrollHeight;
}
function clearLog() {
  log.textContent = '';
  logPanel.hidden = true;
  logPanel.open = false;
  copyLog.textContent = 'Copy log';
}
function progressLine(message) {
  status.textContent = message;
  logLine(message);
}
function failure(message) {
  stop();
  status.textContent = 'Build failed.';
  logLine(`Build failed.\n${message}`);
  logPanel.open = true;
  log.scrollTop = log.scrollHeight;
  logPanel.scrollIntoView({ block: 'nearest' });
}
async function copyTheLog() {
  const text = log.textContent;
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    // Without the clipboard API (or permission), select the text and use the older command.
    const range = document.createRange();
    range.selectNodeContents(log);
    const selection = getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    if (!document.execCommand?.('copy')) { copyLog.textContent = 'Select and copy manually'; return; }
  }
  copyLog.textContent = 'Copied';
  setTimeout(() => { copyLog.textContent = 'Copy log'; }, 2000);
}
copyLog.addEventListener('click', copyTheLog);
download.addEventListener('click', event => { if (!downloadUrl || worker) event.preventDefault(); });
// The size and the version stamp at the end of the file are read locally; nothing is sent anywhere.
async function describe(chosen) {
  const size = `${(chosen.size / 1024 / 1024).toFixed(1)} MB`;
  let stamp = null;
  try { stamp = versionStamp(new Uint8Array(await chosen.slice(-STAMP_SIZE).arrayBuffer())); } catch { stamp = null; }
  if (chosenFile() !== chosen) return;
  dzDetail.textContent = stamp ? `${size} · version ${stamp.version}, build ${stamp.build} · stays on this device` : `${size} · stays on this device`;
  // Build 5.0 already contains the fixes, so the option is only offered for older builds.
  const included = (stamp?.buildMajor ?? 0) >= 5;
  v5Option.hidden = included;
  v5Included.hidden = !included;
  if (included) v5Fixes.checked = false;
}
function changed() {
  resetDownload();
  compiledGame = null;
  clearLog();
  const web = selectedTarget() === 'web';
  missingWeb = web ? supported() : [];
  const chosen = chosenFile();
  dzName.textContent = chosen ? chosen.name : 'Choose RGFX.EXE or drop it here';
  dzDetail.textContent = chosen ? `${(chosen.size / 1024 / 1024).toFixed(1)} MB · stays on this device` : 'Only this one file is needed.';
  dropzone.classList.toggle('has-file', Boolean(chosen));
  v5Option.hidden = false;
  v5Included.hidden = true;
  if (chosen) describe(chosen);
  status.textContent = chosen ? (web && !webKitReady ? '' : 'Ready to build.') : web && folderFiles.length ? 'That folder has no RGFX.EXE. Choose your Redguard installation folder.' : '';
  controls();
}
file.addEventListener('change', changed);
v5Fixes.addEventListener('change', changed);
folder.addEventListener('change', () => {
  folderFiles = [...folder.files];
  document.querySelector('#folder-name').textContent = folderFiles[0]?.webkitRelativePath?.split('/')[0] || 'Choose your Redguard folder';
  changed();
});
dropzone.addEventListener('dragover', event => { event.preventDefault(); dropzone.classList.add('dragging'); });
dropzone.addEventListener('dragleave', () => dropzone.classList.remove('dragging'));
dropzone.addEventListener('drop', event => {
  event.preventDefault();
  dropzone.classList.remove('dragging');
  if (file.disabled || !event.dataTransfer?.files?.length) return;
  file.files = event.dataTransfer.files;
  changed();
});
platforms.addEventListener('change', () => {
  document.querySelector('#detection').textContent = `${{ windows: 'Windows', linux: 'Linux', macos: 'macOS', web: 'Browser' }[selectedTarget()]} selected.`;
  changed();
});
cancel.addEventListener('click', () => { stop(); status.textContent = 'Build cancelled.'; });
build.addEventListener('click', async () => {
  const input = chosenFile();
  const target = selectedTarget();
  if (!input || !target || (target === 'web' && (!webKitReady || missingWeb.length))) return;
  resetDownload();
  compiledGame = null;
  clearLog();
  if (input.size > 32 * 1024 * 1024) { failure('RGFX.EXE must be smaller than 32 MiB. Select the executable rather than an archive or disc image.'); return; }
  if (typeof WebAssembly === 'undefined' || typeof Worker === 'undefined') { failure(`Your browser needs WebAssembly and module workers. ${target === 'web' ? 'Use a current desktop Chrome or Edge.' : 'Use a current desktop browser or the Rust CLI.'}`); return; }
  try {
    const workerUrl = new URL('./worker.js', import.meta.url);
    workerUrl.search = new URL(import.meta.url).search;
    const current = new Worker(workerUrl, { type: 'module' });
    worker = current;
    controls();
    progressLine('Reading your executable locally…');
    if (v5Fixes.checked) progressLine('Version 5 fixes selected.');
    current.onerror = event => {
      if (worker !== current) return;
      failure(event.message
        ? `The build worker stopped: ${event.message}`
        : 'The build worker could not load or run its build tools. Copy this log when reporting the problem.');
    };
    current.onmessage = ({ data }) => {
      if (worker !== current) return;
      if (data.kind === 'progress') progressLine(data.message);
      else if (data.kind === 'llasm') {
        progressLine('Continuing this step on the page itself. The page may not respond for a minute.');
        // Let the message paint before the compiler blocks this thread.
        setTimeout(async () => {
          try {
            const url = new URL('./dlang.js', import.meta.url);
            url.search = new URL(import.meta.url).search;
            const { compile } = await import(url.href);
            const result = await compile(data.source, data.input, data.dmd);
            if (worker === current) current.postMessage({ kind: 'llasm-result', result });
          } catch (cause) { if (worker === current) failure(cause instanceof Error ? cause.message : String(cause)); }
        }, 100);
      }
      else if (data.kind === 'error') failure(data.message);
      else if (data.kind === 'web-complete') {
        compiledGame = data.files;
        stop();
        progressLine('Your browser game is ready. Click Play Redguard to start.');
        logPanel.open = false;
        play.focus();
      }
      else if (data.kind === 'complete') {
        downloadUrl = URL.createObjectURL(new Blob([data.buffer], { type: 'application/zip' }));
        download.href = downloadUrl;
        download.download = `maiko-${target}.zip`;
        stop();
        progressLine('Your package is ready. The download starts now; if it does not, click “Download your ZIP” below.');
        logPanel.open = false;
        download.focus();
        download.click();
      }
    };
    const buffer = await input.arrayBuffer();
    if (worker === current) current.postMessage({ input: buffer, target, v5Fixes: v5Fixes.checked }, [buffer]);
  } catch (cause) { failure(cause instanceof Error ? cause.message : String(cause)); }
});
play.addEventListener('click', async () => {
  if (!compiledGame || play.disabled) return;
  play.disabled = true;
  try { await start(folderFiles, compiledGame); }
  catch (cause) { status.textContent = `Could not start Redguard: ${cause instanceof Error ? cause.message : String(cause)}`; }
  finally { play.disabled = false; }
});
window.addEventListener('pagehide', () => { stop(); resetDownload(); });

controls();
