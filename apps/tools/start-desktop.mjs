import path from 'node:path';
import { spawn } from 'node:child_process';
import { desktopRuntime, projectRoot } from './electron-runtime.mjs';
const runtime = desktopRuntime(),
  environment = { ...process.env };
delete environment.ELECTRON_RUN_AS_NODE;
const child = spawn(
  runtime.executable,
  [path.join(projectRoot, 'apps'), ...process.argv.slice(2)],
  { env: environment, stdio: 'inherit', windowsHide: true },
);
child.once('error', (error) => {
  console.error(error.message);
  process.exitCode = 1;
});
child.once('exit', (code) => {
  process.exitCode = code ?? 1;
});
