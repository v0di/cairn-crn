// Local wallet transport policy. These are not blockchain consensus rules.
export function ipv4(value) {
  if (
    typeof value !== 'string' ||
    !/^(?:0|[1-9][0-9]{0,2})(?:\.(?:0|[1-9][0-9]{0,2})){3}$/.test(value)
  ) {
    throw Error('Use a canonical IPv4 address.');
  }
  const parts = value.split('.').map(Number);
  if (parts.some((x) => x > 255)) {
    throw Error('Invalid IPv4 address.');
  }
  return parts.reduce((n, x) => (n * 256 + x) >>> 0, 0);
}
export function privateIPv4(value) {
  try {
    ipv4(value);
    const [a, b] = value.split('.').map(Number);
    return a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168);
  } catch {
    return false;
  }
}
export function subnet(address, prefix) {
  const value = ipv4(address);
  if (!Number.isInteger(prefix) || prefix < 8 || prefix > 30) {
    throw Error('Unsupported local subnet prefix.');
  }
  const size = 2 ** (32 - prefix),
    first = Math.floor(value / size) * size;
  const text = (n) => [24, 16, 8, 0].map((shift) => (n >>> shift) & 255).join('.');
  if (
    !privateIPv4(address) ||
    !privateIPv4(text(first)) ||
    !privateIPv4(text(first + size - 1)) ||
    value === first ||
    value === first + size - 1
  ) {
    throw Error('Choose a private LAN host and subnet.');
  }
  return text(first) + '/' + prefix;
}
export function inSubnet(address, network) {
  try {
    if (address?.startsWith('::ffff:')) {
      address = address.slice(7);
    }
    const [base, bits, extra] = network.split('/'),
      prefix = Number(bits);
    if (extra !== undefined || String(prefix) !== bits || prefix < 8 || prefix > 30) {
      return false;
    }
    const size = 2 ** (32 - prefix),
      first = ipv4(base);
    return first % size === 0 && Math.floor(ipv4(address) / size) * size === first;
  } catch {
    return false;
  }
}
