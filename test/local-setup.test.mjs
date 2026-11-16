import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { boundedJSON, validRequest, startControl, control } from '../tools/local-setup/control.mjs';

test('setup control rejects unauthorized, unknown, malformed and oversized requests', () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'cairn-control-'));
  try {
    const token = 'a'.repeat(64);
    const request = { format: 1, id: 'b'.repeat(32), method: 'stop', token };
    assert.equal(validRequest(request, token), true);
    for (const invalid of [
      null,
      {},
      { ...request, token: 'c'.repeat(64) },
      { ...request, method: 'mine' },
      { ...request, format: 2 },
      { ...request, extra: 1 },
      { ...request, id: 'x' },
    ]) {
      assert.equal(validRequest(invalid, token), false);
    }
    const file = path.join(root, 'request.json');
    fs.writeFileSync(file, JSON.stringify(request));
    assert.deepEqual(boundedJSON(file), request);
    fs.writeFileSync(file, 'x'.repeat(513));
    assert.throws(() => boundedJSON(file), /control-size/);
    fs.writeFileSync(file, Buffer.from([0xff]));
    assert.throws(() => boundedJSON(file));
    fs.writeFileSync(file, '{');
    assert.throws(() => boundedJSON(file));
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test('setup lifecycle serializes clients, refreshes once, rotates tokens and stops control', async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), 'cairn-control-'));
  let refreshes = 0,
    stops = 0,
    close;
  try {
    close = startControl(root, {
      'refresh-phone': async () => {
        refreshes++;
      },
      stop: async () => {
        stops++;
        close();
      },
    });
    const first = control(root, 'refresh-phone');
    await assert.rejects(control(root, 'stop'), /EEXIST/);
    assert.deepEqual(await first, { method: 'refresh-phone', completed: true });
    assert.equal(refreshes, 1);
    await new Promise((resolve) => {
      setTimeout(resolve, 500);
    });
    assert.equal(refreshes, 1);
    const old = fs.readFileSync(path.join(root, 'control.token'), 'utf8');
    close();
    close = startControl(root, {
      'refresh-phone': async () => {
        refreshes++;
      },
      stop: async () => {
        stops++;
        close();
      },
    });
    assert.notEqual(fs.readFileSync(path.join(root, 'control.token'), 'utf8'), old);
    assert.deepEqual(await control(root, 'stop'), { method: 'stop', completed: true });
    assert.equal(stops, 1);
    assert.equal(refreshes, 1);
  } finally {
    close?.();
    fs.rmSync(root, { recursive: true, force: true });
  }
});
