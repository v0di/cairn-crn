import fs from 'node:fs';
import path from 'node:path';
import { randomBytes } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { atomicWrite, stable, parseJSON, safeEqual, need, sleep } from '../../src/util.mjs';

// Private filesystem control: no extra socket, credentials in argv or wallet access.
export function boundedJSON(file, limit = 512) {
  const fd = fs.openSync(file, 'r');
  try {
    need(fs.fstatSync(fd).isFile(), 'control-file');
    const bytes = Buffer.alloc(limit + 1);
    const count = fs.readSync(fd, bytes, 0, bytes.length, 0);
    need(count <= limit, 'control-size');
    return parseJSON(bytes.subarray(0, count), limit);
  } finally {
    fs.closeSync(fd);
  }
}
export function validRequest(value, token) {
  return Boolean(
    value &&
    value.format === 1 &&
    Object.keys(value).sort().join(',') === 'format,id,method,token' &&
    typeof value.id === 'string' &&
    /^[0-9a-f]{32}$/.test(value.id) &&
    ['stop', 'refresh-phone'].includes(value.method) &&
    typeof value.token === 'string' &&
    /^[0-9a-f]{64}$/.test(value.token) &&
    safeEqual(value.token, token),
  );
}
export function startControl(root, actions) {
  const requestFile = path.join(root, 'control.request.json');
  const responseFile = path.join(root, 'control.response.json');
  const token = randomBytes(32).toString('hex');
  atomicWrite(path.join(root, 'control.token'), token);
  let busy = false,
    closed = false,
    handled;
  const poll = async () => {
    if (busy || closed || !fs.existsSync(requestFile)) {
      return;
    }
    busy = true;
    try {
      const request = boundedJSON(requestFile);
      if (!validRequest(request, token) || request.id === handled) {
        return;
      }
      handled = request.id;
      try {
        await actions[request.method]();
        atomicWrite(responseFile, stable({ format: 1, id: request.id, ok: true }));
      } catch {
        atomicWrite(
          responseFile,
          stable({
            format: 1,
            id: request.id,
            ok: false,
            error: 'Control action failed; inspect service log',
          }),
        );
      }
    } catch {
      // Malformed or unauthenticated files never cause service actions or disclose state.
    } finally {
      busy = false;
    }
  };
  fs.watchFile(requestFile, { interval: 250 }, poll);
  return () => {
    closed = true;
    fs.unwatchFile(requestFile, poll);
  };
}
export async function control(root, method, timeout = 10000) {
  need(['stop', 'refresh-phone'].includes(method), 'control-method');
  const lease = path.join(root, 'control.client-lock');
  // Serialize clients. A crashed client's lease is an explicit recovery condition.
  fs.mkdirSync(lease, { mode: 0o700 });
  try {
    const token = fs.readFileSync(path.join(root, 'control.token'), 'utf8');
    need(/^[0-9a-f]{64}$/.test(token), 'control-token');
    const id = randomBytes(16).toString('hex');
    atomicWrite(path.join(root, 'control.request.json'), stable({ format: 1, id, method, token }));
    const deadline = Date.now() + timeout;
    while (Date.now() < deadline) {
      await sleep(100);
      try {
        const reply = boundedJSON(path.join(root, 'control.response.json'));
        if (reply.format === 1 && reply.id === id) {
          need(reply.ok === true, 'control-action-failed');
          return { method, completed: true };
        }
      } catch (error) {
        if (error.code !== 'ENOENT') {
          throw error;
        }
      }
    }
    throw new Error('Control timed out; outcome uncertain, inspect service status before retrying');
  } finally {
    fs.rmdirSync(lease);
  }
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    console.log(stable(await control(path.resolve(process.argv[2]), process.argv[3])));
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
