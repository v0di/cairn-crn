import test from 'node:test';
import assert from 'node:assert/strict';
import { address, bytes } from '../shared/protocol.mjs';
import { scannedAddress, gatewayEndpoint, pairingQR, parsePairingQR } from '../shared/qr.mjs';
const time = 1800000000000;
const pub = bytes('d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a');
const details = {
  urls: ['https://localhost:39491'],
  code: 'ab'.repeat(16),
  expires: time + 600000,
};
test('address QR accepts only a canonical checksummed address on the selected network', () => {
  const destination = address('regtest', pub);
  assert.equal(scannedAddress(destination, 'regtest'), destination);
  for (const value of [
    destination.slice(0, -1) + (destination.endsWith('0') ? '1' : '0'),
    address('mainnet', pub),
    'https://example.com',
    'cairn:' + destination,
    'x'.repeat(1025),
    '<script>alert(1)</script>',
  ]) {
    assert.throws(() => scannedAddress(value, 'regtest'));
  }
});
test('canonical JSON pairing QR bounds, versions, fields, expiry and credential separation', () => {
  const value = pairingQR(details, 'regtest', time),
    decoded = JSON.parse(value);
  assert.deepEqual(parsePairingQR(value, time), {
    endpoint: details.urls[0],
    code: details.code,
    expires: details.expires,
    network: 'regtest',
  });
  assert(value.length < 1024);
  assert.equal(decoded.endpoint.includes(details.code), false);
  assert.equal(value.startsWith('https:'), false);
  const bad = [
    { ...decoded, version: 2 },
    { ...decoded, type: 'other' },
    { ...decoded, extra: 1 },
    { ...decoded, network: 'constructor' },
    { ...decoded, code: [decoded.code] },
    { ...decoded, network: ['regtest'] },
    { ...decoded, expires: String(decoded.expires) },
  ];
  for (const data of bad) {
    assert.throws(() => parsePairingQR(JSON.stringify(data), time));
  }
  for (const invalid of [
    value.slice(0, -1) + ',"code":"' + details.code + '"}',
    value + '#fragment',
    'x'.repeat(1025),
    '\n' + value,
    JSON.stringify(decoded, null, 2),
    value.replace('"code"', '"\\u0063ode"'),
    'cairn-pair://v1?code=' + details.code,
  ]) {
    assert.throws(() => parsePairingQR(invalid, time));
  }
  assert.throws(() => parsePairingQR(value, details.expires), /expired/);
  assert.throws(() => parsePairingQR(value, time - 700000), /clock/);
  const missing = { ...decoded };
  delete missing.network;
  assert.throws(() => parsePairingQR(JSON.stringify(missing), time));
});
test('pairing QR forbids cleartext, credentials, paths, queries and control characters in endpoint', () => {
  for (const endpoint of [
    'http://localhost:39491',
    'https://user:password@localhost',
    'https://localhost/path',
    'https://localhost/?secret=x',
    'https://localhost/#x',
    'https://local\nhost',
    null,
  ]) {
    assert.throws(() => gatewayEndpoint(endpoint));
    assert.throws(() => pairingQR({ ...details, urls: [endpoint] }, 'regtest', time));
  }
  assert.equal(gatewayEndpoint('https://localhost:39491/'), 'https://localhost:39491');
});
