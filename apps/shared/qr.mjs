import { address, decodeAddress, networks } from './protocol.mjs';
export function gatewayEndpoint(value) {
  if (typeof value !== 'string' || value.length > 256 || /[\u0000-\u0020\u007f]/.test(value)) {
    throw new Error('Use a valid HTTPS gateway root URL.');
  }
  const url = new URL(value);
  if (
    url.protocol !== 'https:' ||
    url.username ||
    url.password ||
    url.search ||
    url.hash ||
    !url.hostname ||
    !['', '/'].includes(url.pathname)
  ) {
    throw new Error('Use an HTTPS gateway without credentials, a path or a query.');
  }
  return url.origin;
}
export function scannedAddress(value, network) {
  if (typeof value !== 'string' || value.length > 256) {
    throw new Error('This QR code is not a Cairn receiving address.');
  }
  const result = value.trim();
  const publicKey = decodeAddress(network, result);
  if (address(network, publicKey) !== result) {
    throw new Error('Scan the plain Cairn receiving-address QR, without a URI or payment options.');
  }
  return result;
}
function invitation({ network, endpoint, code, expires }) {
  // Fixed-order canonical JSON detects duplicate/extra/escaped fields on re-encoding.
  // Enrollment codes never enter an HTTP URL or a navigation link.
  return JSON.stringify({ type: 'cairn-pair', version: 1, network, endpoint, code, expires });
}
export function parsePairingQR(value, time = Date.now()) {
  if (typeof value !== 'string' || value.length > 1024 || /[^\x21-\x7e]/.test(value)) {
    throw new Error('Invalid Cairn pairing QR code.');
  }
  let data;
  try {
    data = JSON.parse(value);
  } catch {
    throw new Error('Invalid Cairn pairing QR code.');
  }
  if (
    !data ||
    typeof data !== 'object' ||
    Array.isArray(data) ||
    data.type !== 'cairn-pair' ||
    data.version !== 1 ||
    Object.keys(data).sort().join(',') !== 'code,endpoint,expires,network,type,version'
  ) {
    throw new Error('Unsupported Cairn pairing QR code.');
  }
  const { code, network, expires } = data;
  if (
    typeof code !== 'string' ||
    !/^[0-9a-f]{32}$/.test(code) ||
    typeof network !== 'string' ||
    !Object.hasOwn(networks, network) ||
    !Number.isSafeInteger(expires) ||
    String(expires).length !== 13
  ) {
    throw new Error('Invalid Cairn pairing details.');
  }
  if (!Number.isSafeInteger(time) || expires <= time || expires > time + 660000) {
    throw new Error('Pairing QR expired or phone clock differs. Refresh the desktop code.');
  }
  const result = { network, endpoint: gatewayEndpoint(data.endpoint), code, expires };
  if (invitation(result) !== value) {
    throw new Error('Noncanonical Cairn pairing QR code.');
  }
  return result;
}
export function pairingQR(pairing, network, time = Date.now()) {
  const result = invitation({
    network,
    endpoint: gatewayEndpoint(pairing.urls[0]),
    code: pairing.code,
    expires: pairing.expires,
  });
  parsePairingQR(result, time);
  return result;
}
