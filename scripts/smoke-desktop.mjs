import { spawn } from 'node:child_process';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout } from 'node:timers/promises';

const binary = resolve(process.argv[2] || 'src-tauri/target/debug/git-jun' + (process.platform === 'win32' ? '.exe' : ''));
const root = await mkdtemp(join(tmpdir(), 'gitjun-smoke-'));
const marker = join(root, 'ready');
const child = spawn(binary, [], { env: { ...process.env, GITJUN_SMOKE_MARKER: marker }, stdio: 'inherit' });
let error;
const stopped = new Promise((done) => {
  child.once('error', (err) => { error = err; done(); });
  child.once('exit', done);
});
try {
  for (let i = 0; i < 300; i++) {
    if (error) throw error;
    if (child.exitCode !== null || child.signalCode !== null) throw new Error('Desktop exited before React mounted');
    if (await readFile(marker, 'utf8').catch(() => '') === 'ready') {
      console.log('React mounted through native IPC:', process.platform, process.arch);
      break;
    }
    if (i === 299) throw new Error('Desktop readiness timed out');
    await setTimeout(100);
  }
} finally {
  if (child.pid) child.kill();
  await stopped;
  await rm(root, { recursive: true, force: true });
}
