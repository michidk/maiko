// Build the browser version of Redguard (web/play/) from an owned RGFX.EXE.
//
// usage: bun tools/web_build.mjs RGFX.EXE MACOS_KIT.zip OUTPUT_DIRECTORY [--v5-fixes]
//
// The Mac kit supplies the translator (SR's LLasm backend, the browser D compiler running LLasm),
// as for a Mac package; the steps after it differ:
//   1. SR and LLasm translate RGFX.EXE with 32-bit addresses (Builder.finish_web, web_adapter),
//   2. LLVM in platforms/web/Dockerfile compiles the result and SR's instruction helpers to wasm32,
//   3. Cargo links them with the runtime (maiko-host, `llasm` feature) and wasm-bindgen writes the
//      module's JavaScript bindings,
//   4. the play page is copied beside them.
// Serve OUTPUT_DIRECTORY over HTTPS (or from localhost) and open it in Chrome or Edge. The output
// contains code derived from the player's executable and must not be redistributed.
import { spawnSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { join, resolve } from 'node:path';

const ROOT = resolve(import.meta.dir, '..');
const SR_COMMIT = 'ac690ddf3010bc3d2c875cb1b5e8da4f53a8d5b3';
const IMAGE = 'maiko-web-tools:13';
// SR helpers that take a single-precision union by value; see crates/runtime/rust/llasm.rs.
const INDIRECT = ['fadd', 'fcom', 'fcomp', 'fdiv', 'fdivr', 'fld', 'fmul', 'fsub', 'fsubr'];
const OFFSET_LAYOUT = 'target datalayout = "e-p:32:32-f64:32:64-n32"';
const WASM_LAYOUT = 'target datalayout = "e-m:e-p:32:32-p10:8:8-p20:8:8-i64:64-n32:64-S128-ni:1:10:20"\ntarget triple = "wasm32-unknown-unknown"';
const FEATURES = '+tail-call,+bulk-memory,+nontrapping-fptoint,+sign-ext,+mutable-globals';

const args = process.argv.slice(2);
const v5Fixes = args.includes('--v5-fixes');
const [exePath, kitPath, outputPath] = args.filter(arg => arg !== '--v5-fixes');
if (!outputPath) throw new Error('usage: bun tools/web_build.mjs RGFX.EXE MACOS_KIT.zip OUTPUT_DIRECTORY [--v5-fixes]');
const output = resolve(outputPath);

function run(command, commandArgs, options = {}) {
  const result = spawnSync(command, commandArgs, { stdio: 'inherit', cwd: ROOT, ...options });
  if (result.status !== 0) throw new Error(`${command} ${commandArgs.slice(0, 3).join(' ')}… failed`);
  return result;
}
const step = message => console.log(`[web] ${message}`);

mkdirSync(output, { recursive: true });
const scratch = mkdtempSync(join(ROOT, '.cache', 'web-build-'));
try {
  const metadata = JSON.parse(spawnSync('cargo', ['metadata', '--format-version=1', '--no-deps', '--locked'], { cwd: ROOT, encoding: 'utf8' }).stdout);
  const target = metadata.target_directory;

  step('Building the patcher for this machine');
  run('cargo', ['build', '--locked', '--release', '-p', 'maiko-patcher', '--lib', '--target', 'wasm32-unknown-unknown']);
  run('wasm-bindgen', ['--target', 'web', '--out-dir', join(scratch, 'pkg'), join(target, 'wasm32-unknown-unknown/release/maiko_patcher.wasm')]);
  run('cargo', ['run', '-q', '--locked', '-p', 'maiko-patcher', '--bin', 'maiko-kit', '--', 'web-tools', resolve(kitPath), scratch]);
  copyFileSync(join(ROOT, 'web/wasi.js'), join(scratch, 'wasi.js'));

  step('Translating RGFX.EXE');
  const { default: init, Builder } = await import(join(scratch, 'pkg/maiko_patcher.js'));
  const { runWasi, runLlasm } = await import(join(scratch, 'wasi.js'));
  await init({ module_or_path: readFileSync(join(scratch, 'pkg/maiko_patcher_bg.wasm')) });
  const builder = new Builder(readFileSync(exePath), readFileSync(kitPath), 'macos', v5Fixes);
  const log = line => { if (!/: warning: /.test(line)) console.log(line); };
  let files = builder.prepare();
  const sr = await WebAssembly.compile(builder.tool('sr-llasm'));
  const segments = Array.from({ length: 7 }, (_, index) => ['code', 'data'].map(kind => `seg${String(index + 1).padStart(2, '0')}_${kind}.llinc`)).flat();
  files = await runWasi(sr, ['sr', 'RGFX.EXE', 'rgfx.llasm'], files, ['rgfx.llasm', ...segments], log);
  files = builder.finish_web(files);
  const adapter = { asset: () => builder.web_adapter(), tool: name => builder.tool(name) };
  let ir = new TextDecoder().decode(await runLlasm(adapter, files, null));
  builder.free();
  if (!ir.startsWith(`${OFFSET_LAYOUT}\n`)) throw new Error('LLasm did not produce 32-bit LLVM input.');
  writeFileSync(join(scratch, 'game.ll'), WASM_LAYOUT + ir.slice(OFFSET_LAYOUT.length));
  ir = null;

  step('Preparing SR instruction helpers');
  if (!existsSync(join(ROOT, '.cache/sr'))) run('git', ['clone', '--no-checkout', 'https://github.com/M-HT/SR.git', join(ROOT, '.cache/sr')]);
  const helpers = join(scratch, 'sr');
  mkdirSync(helpers);
  const archive = spawnSync('git', ['-C', join(ROOT, '.cache/sr'), 'archive', SR_COMMIT, 'SR/llasm-support'], { maxBuffer: 1 << 26 });
  if (archive.status !== 0) throw new Error('The pinned SR commit is missing from .cache/sr');
  run('tar', ['-x', '-C', helpers], { input: archive.stdout, stdio: ['pipe', 'inherit', 'inherit'] });
  // A repository of its own, so the patch paths are not taken relative to this one.
  run('git', ['init', '-q'], { cwd: helpers });
  run('git', ['apply', '--include=SR/llasm-support/*', join(ROOT, 'patches/sr-llasm.patch')], { cwd: helpers });

  step('Compiling to WebAssembly');
  run('docker', ['build', '-q', '-t', IMAGE, join(ROOT, 'platforms/web')]);
  const renames = INDIRECT.map(name => `-Dx87_${name}_float=x87_${name}_float_indirect`).join(' ');
  const sources = readdirSync(join(helpers, 'SR/llasm-support')).filter(name => name.endsWith('.c') && name !== 'llasm_int.c');
  const compile = [
    'set -e',
    'opt -O2 game.ll -o game.bc',
    `llc -O2 -filetype=obj -mattr=${FEATURES} game.bc -o game.o`,
    ...sources.map(name => `clang++ --target=wasm32-unknown-unknown -isystem /usr/include/wasm32-wasi -x c++ -std=c++11 -O2 -fno-exceptions ${renames} -I sr/SR/llasm-support -c sr/SR/llasm-support/${name} -o ${name.replace(/\.c$/, '.o')}`),
  ].join('\n');
  run('docker', ['run', '--rm', '--user', `${process.getuid()}:${process.getgid()}`, '-v', `${scratch}:/work`, '-w', '/work', IMAGE, 'sh', '-c', compile]);
  rmSync(join(scratch, 'game.ll'));
  rmSync(join(scratch, 'game.bc'));

  step('Linking the game module');
  const objects = ['game.o', ...sources.map(name => name.replace(/\.c$/, '.o'))].map(name => join(scratch, name));
  // Cargo does not see the objects; a new source time makes it link them again.
  const now = new Date();
  utimesSync(join(ROOT, 'crates/runtime/host/lib.rs'), now, now);
  run('cargo', ['rustc', '--locked', '--release', '-p', 'maiko-host', '--features', 'llasm', '--target', 'wasm32-unknown-unknown', '--crate-type', 'cdylib', '--',
    // The game's addresses are 32-bit and its pointers are signed in places: keep memory below 2 GiB.
    '-C', 'link-arg=--max-memory=2147483648', '-C', 'link-arg=--unresolved-symbols=report-all',
    ...objects.flatMap(object => ['-C', `link-arg=${object}`])]);
  rmSync(join(output, 'game'), { recursive: true, force: true });
  run('wasm-bindgen', ['--target', 'web', '--no-typescript', '--out-dir', join(output, 'game'), '--out-name', 'maiko', join(target, 'wasm32-unknown-unknown/release/maiko_host.wasm')]);
  for (const name of ['index.html', 'host.js', 'play.js']) copyFileSync(join(ROOT, 'web/play', name), join(output, name));
  const module = readFileSync(join(output, 'game/maiko_bg.wasm'));
  step(`Done: ${output} (game module ${module.length} bytes, sha256 ${createHash('sha256').update(module).digest('hex')})`);
} finally {
  rmSync(scratch, { recursive: true, force: true });
}
