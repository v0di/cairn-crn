// Cache budgets count encoded bytes, not a promise about total process RSS.
export class ByteCache {
  constructor(maxEntries, maxBytes) {
    if (
      !Number.isSafeInteger(maxEntries) ||
      maxEntries < 1 ||
      !Number.isSafeInteger(maxBytes) ||
      maxBytes < 1
    ) {
      throw new Error('cache-limit');
    }
    this.maxEntries = maxEntries;
    this.maxBytes = maxBytes;
    this.items = new Map();
    this.bytes = 0;
  }
  get(key) {
    const item = this.items.get(key);
    if (!item) {
      return undefined;
    }
    this.items.delete(key);
    this.items.set(key, item);
    return item.value;
  }
  set(key, value, bytes) {
    if (!Number.isSafeInteger(bytes) || bytes < 0) {
      throw new Error('cache-size');
    }
    this.delete(key);
    if (bytes > this.maxBytes) {
      return false;
    }
    this.items.set(key, { value, bytes });
    this.bytes += bytes;
    while (this.items.size > this.maxEntries || this.bytes > this.maxBytes) {
      this.delete(this.items.keys().next().value);
    }
    return true;
  }
  delete(key) {
    const item = this.items.get(key);
    if (!item) {
      return false;
    }
    this.items.delete(key);
    this.bytes -= item.bytes;
    return true;
  }
  clear() {
    this.items.clear();
    this.bytes = 0;
  }
  stats() {
    return {
      entries: this.items.size,
      encodedBytes: this.bytes,
      maxEntries: this.maxEntries,
      maxEncodedBytes: this.maxBytes,
    };
  }
}
