import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { payloadManifest, verifyRuntime, runtimePin } from '../tools/electron-runtime.mjs';
import { temp } from '../../test/helpers.mjs';
test('pinned desktop payload validation rejects corruption, unexpected files and path escape', () => {
  const dir = temp('desktop-runtime'),
    pin = { version: '45.3.3', sha256: '11'.repeat(32), executable: 'fixture.bin' };
  const file = path.join(dir, 'fixture.bin');
  fs.writeFileSync(file, 'integrity fixture, never executed');
  fs.writeFileSync(path.join(dir, 'version'), '45.3.3');
  const receipt = {
    format: 1,
    version: pin.version,
    archiveSha256: pin.sha256,
    files: payloadManifest(dir),
  };
  fs.writeFileSync(path.join(dir, 'cairn-runtime.json'), JSON.stringify(receipt));
  assert.equal(verifyRuntime(dir, pin).executable, file);
  fs.writeFileSync(file, 'corrupted');
  assert.throws(() => verifyRuntime(dir, pin), /payload-corrupt/);
  fs.writeFileSync(file, 'integrity fixture, never executed');
  fs.writeFileSync(path.join(dir, 'unexpected'), 'extra');
  assert.throws(() => verifyRuntime(dir, pin), /payload-corrupt/);
  fs.unlinkSync(path.join(dir, 'unexpected'));
  receipt.files[0].file = '../outside';
  fs.writeFileSync(path.join(dir, 'cairn-runtime.json'), JSON.stringify(receipt));
  assert.throws(() => verifyRuntime(dir, pin), /runtime-path/);
  const actual = runtimePin();
  assert.equal(actual.version, '45.3.3');
  assert.equal(actual.node, '24.22.3');
});
