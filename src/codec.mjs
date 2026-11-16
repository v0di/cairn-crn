import { need } from './util.mjs';

export class Writer {
  constructor() {
    this.parts = [];
  }
  bytes(v, n = v.length) {
    need(Buffer.isBuffer(v) && v.length === n, 'bytes-length');
    this.parts.push(v);
    return this;
  }
  int(v, n) {
    const x = BigInt(v);
    need(x >= 0n && x < 1n << BigInt(n * 8), 'integer-range');
    const b = Buffer.alloc(n);
    let z = x;
    for (let i = n - 1; i >= 0; i--) {
      b[i] = Number(z & 255n);
      z >>= 8n;
    }
    this.parts.push(b);
    return this;
  }
  done() {
    return Buffer.concat(this.parts);
  }
}
export class Reader {
  constructor(b, max = 1048576) {
    need(Buffer.isBuffer(b) && b.length <= max, 'size');
    this.b = b;
    this.i = 0;
  }
  bytes(n) {
    need(Number.isSafeInteger(n) && n >= 0 && this.i + n <= this.b.length, 'truncated');
    const b = this.b.subarray(this.i, this.i + n);
    this.i += n;
    return b;
  }
  int(n) {
    let x = 0n;
    for (const c of this.bytes(n)) {
      x = (x << 8n) | BigInt(c);
    }
    return x;
  }
  count(n, max) {
    const c = Number(this.int(n));
    need(c <= max, 'count');
    return c;
  }
  end() {
    need(this.i === this.b.length, 'trailing');
  }
}
