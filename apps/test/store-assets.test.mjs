import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { inflateSync } from 'node:zlib';

test('committed store artwork has required dimensions and PNG colour formats', () => {
  for (const [file, width, height, colour] of [
    ['ios/App/App/Assets.xcassets/AppIcon.appiconset/AppIcon-512@2x.png', 1024, 1024, 2],
    ['store/assets/app-icon-1024.png', 1024, 1024, 2],
    ['store/assets/play-icon-512.png', 512, 512, 6],
    ['store/assets/play-feature-1024x500.png', 1024, 500, 2],
  ]) {
    const bytes = fs.readFileSync(new URL('../mobile/' + file, import.meta.url));
    assert.equal(bytes.subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
    assert.equal(bytes.readUInt32BE(16), width, file);
    assert.equal(bytes.readUInt32BE(20), height, file);
    assert.equal(bytes[24], 8, '8-bit channels');
    assert.equal(bytes[25], colour, file);
    assert.equal(bytes[28], 0, 'non-interlaced');
    const compressed = [];
    for (let offset = 8; offset < bytes.length;) {
      const size = bytes.readUInt32BE(offset);
      assert.ok(offset + 12 + size <= bytes.length);
      if (bytes.subarray(offset + 4, offset + 8).toString() === 'IDAT') {
        compressed.push(bytes.subarray(offset + 8, offset + 8 + size));
      }
      offset += 12 + size;
    }
    const pixels = inflateSync(Buffer.concat(compressed));
    assert.equal(pixels.length, (width * (colour === 6 ? 4 : 3) + 1) * height);
  }
});
