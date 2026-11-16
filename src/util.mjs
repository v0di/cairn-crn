import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { spawnSync } from 'node:child_process';
import { randomBytes, timingSafeEqual } from 'node:crypto';

export class RuleError extends Error {
  constructor(code, temporary = false) {
    super(code);
    this.name = 'RuleError';
    this.code = code;
    this.temporary = temporary;
  }
}
export function need(ok, code = 'invalid') {
  if (!ok) {
    throw new RuleError(code);
  }
}
export function hex(b) {
  return Buffer.from(b).toString('hex');
}
export function unhex(s, n) {
  need(typeof s === 'string' && s.length % 2 === 0 && /^[0-9a-f]*$/.test(s), 'hex');
  if (n !== undefined) {
    need(s.length === n * 2, 'hex-length');
  }
  return Buffer.from(s, 'hex');
}
export function stable(v, depth = 0) {
  need(depth <= 8, 'json-depth');
  if (v === null || typeof v === 'string' || typeof v === 'boolean') {
    return JSON.stringify(v);
  }
  if (typeof v === 'bigint') {
    return JSON.stringify(v.toString());
  }
  if (typeof v === 'number') {
    need(Number.isSafeInteger(v), 'json-number');
    return String(v);
  }
  if (Array.isArray(v)) {
    return '[' + v.map((x) => stable(x, depth + 1)).join(',') + ']';
  }
  need(typeof v === 'object' && v !== null, 'json-type');
  return (
    '{' +
    Object.keys(v)
      .sort()
      .map((k) => JSON.stringify(k) + ':' + stable(v[k], depth + 1))
      .join(',') +
    '}'
  );
}
export function parseJSON(b, max = 2100000) {
  need(b.length <= max, 'json-size');
  const s = b.toString('utf8');
  need(Buffer.from(s, 'utf8').equals(b), 'invalid-utf8');
  // Bound nesting before parsing, including maliciously deep inputs.
  let depth = 0,
    quoted = false,
    escaped = false;
  for (const c of s) {
    if (quoted) {
      if (escaped) {
        escaped = false;
      } else if (c === '\\') {
        escaped = true;
      } else if (c === '"') {
        quoted = false;
      }
    } else if (c === '"') {
      quoted = true;
    } else if (c === '{' || c === '[') {
      depth++;
      need(depth <= 8, 'json-depth');
    } else if (c === '}' || c === ']') {
      depth--;
    }
  }
  const v = JSON.parse(s);
  need(stable(v) === s, 'noncanonical-json'); // also rejects duplicate keys and invalid UTF-8
  return v;
}
export function fields(v, keys) {
  need(v && !Array.isArray(v) && typeof v === 'object', 'object');
  need(Object.keys(v).sort().join(',') === [...keys].sort().join(','), 'fields');
}
export function secureMode(p, directory = false) {
  if (process.platform === 'win32') {
    const account = `${process.env.USERDOMAIN || os.hostname()}\\${os.userInfo().username}`;
    const r = spawnSync(
      'icacls.exe',
      [p, '/inheritance:r', '/grant:r', `${account}:${directory ? '(OI)(CI)' : ''}(F)`],
      { windowsHide: true, encoding: 'utf8' },
    );
    need(r.status === 0, 'restrict-acl-failed');
  } else {
    fs.chmodSync(p, directory ? 0o700 : 0o600);
  }
}
export function privateDir(p) {
  fs.mkdirSync(p, { recursive: true, mode: 0o700 });
  need(!fs.lstatSync(p).isSymbolicLink(), 'symlink-directory');
  secureMode(p, true);
}
export function atomicWrite(p, data, overwrite = true) {
  privateDir(path.dirname(p));
  // Directory lease serialises cooperating writers without hard links (unavailable
  // in some Windows sandboxes). A crashed writer leaves a visible recovery lock.
  const lease = p + '.write-lock';
  fs.mkdirSync(lease, { mode: 0o700 });
  const temp = p + '.' + randomBytes(8).toString('hex') + '.tmp';
  let fd;
  try {
    if (!overwrite) {
      need(!fs.existsSync(p), 'already-exists');
    }
    fd = fs.openSync(temp, 'wx', 0o600);
    secureMode(temp);
    fs.writeFileSync(fd, data);
    fs.fsyncSync(fd);
    fs.closeSync(fd);
    fd = undefined;
    fs.renameSync(temp, p);
    if (process.platform !== 'win32') {
      const d = fs.openSync(path.dirname(p), 'r');
      try {
        fs.fsyncSync(d);
      } finally {
        fs.closeSync(d);
      }
    }
  } finally {
    if (fd !== undefined) {
      fs.closeSync(fd);
    }
    if (fs.existsSync(temp)) {
      fs.unlinkSync(temp);
    }
    fs.rmdirSync(lease);
  }
}
export function safeEqual(a, b) {
  const left = Buffer.from(a),
    right = Buffer.from(b);
  return left.length === right.length && timingSafeEqual(left, right);
}
export const now = () => BigInt(Math.floor(Date.now() / 1000));
export const sleep = (ms) =>
  new Promise((resolve) => {
    setTimeout(resolve, ms);
  });
export function decimal(s, max = (1n << 64n) - 1n) {
  need(typeof s === 'string' && /^(0|[1-9][0-9]{0,19})$/.test(s), 'integer');
  const n = BigInt(s);
  need(n <= max, 'integer-range');
  return n;
}
