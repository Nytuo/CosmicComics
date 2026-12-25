/**
 * Builds the browser client's Rust part (src-tauri/crates/cosmic-web) to
 * src-tauri/target/cosmic-web/. Needs cargo and the wasm32-unknown-unknown
 * target. The matching wasm-bindgen is installed under src-tauri/target/tools,
 * unless it is already in the PATH.
 */
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', 'src-tauri');
const target = process.env.CARGO_TARGET_DIR ?? join(root, 'target');
const run = (command, args) =>
  execFileSync(command, args, { cwd: root, stdio: 'inherit' });

// The tool and the library must have the same version, to the last digit.
const lock = readFileSync(join(root, 'Cargo.lock'), 'utf8');
const version = /name = "wasm-bindgen"\r?\nversion = "([^"]+)"/.exec(lock)?.[1];
if (!version) throw new Error('wasm-bindgen is missing from Cargo.lock');

function isRightVersion(command) {
  try {
    const answer = execFileSync(command, ['--version'], { encoding: 'utf8' });
    return answer.trim().endsWith(` ${version}`);
  } catch {
    return false;
  }
}

function findBindgen() {
  if (isRightVersion('wasm-bindgen')) return 'wasm-bindgen';
  const tools = join(target, 'tools');
  const suffix = process.platform === 'win32' ? '.exe' : '';
  const local = join(tools, 'bin', `wasm-bindgen${suffix}`);
  if (!existsSync(local) || !isRightVersion(local)) {
    run('cargo', [
      ...['install', 'wasm-bindgen-cli', '--version', version, '--locked'],
      ...['--root', tools, '--force'],
    ]);
  }
  return local;
}

run('cargo', [
  ...['build', '--package', 'cosmic-web', '--profile', 'wasm'],
  ...['--target', 'wasm32-unknown-unknown', '--locked'],
]);
run(findBindgen(), [
  join(target, 'wasm32-unknown-unknown', 'wasm', 'cosmic_web.wasm'),
  ...['--target', 'web', '--no-typescript'],
  ...['--out-dir', join(root, 'target', 'cosmic-web')],
]);
