import { stable, parseJSON, fields, need, hex, unhex, decimal } from './util.mjs';
import { MAX_MONEY } from './consensus.mjs';

export const MAX_UNDO = 8 * 1024 * 1024;
const digest = (value) => typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);
const rows = (values) =>
  [...values]
    .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
    .map(([point, output]) => [
      point,
      hex(output.pub),
      String(output.amount),
      output.height,
      output.coinbase,
    ]);
export function encodeUndo(block, parent, delta) {
  const raw = Buffer.from(
    stable({
      format: 1,
      block,
      parent,
      removed: rows(delta.removed),
      added: rows(delta.added),
      ids: delta.ids,
    }),
  );
  need(raw.length <= MAX_UNDO, 'undo-size');
  return raw;
}
function coins(values) {
  need(Array.isArray(values) && values.length <= 32768, 'undo-count');
  const result = new Map();
  let previous = '';
  for (const value of values) {
    need(Array.isArray(value) && value.length === 5, 'undo-output');
    const [point, pub, amount, height, coinbase] = value;
    need(
      typeof point === 'string' &&
        /^[0-9a-f]{64}:(0|[1-9][0-9]{0,9})$/.test(point) &&
        Number(point.split(':')[1]) <= 0xffffffff &&
        point > previous,
      'undo-point',
    );
    need(
      Number.isInteger(height) &&
        height >= 0 &&
        height <= 0xffffffff &&
        typeof coinbase === 'boolean',
      'undo-height-kind',
    );
    const quantity = decimal(amount, MAX_MONEY);
    need(quantity > 0n, 'undo-amount');
    result.set(point, { pub: unhex(pub, 32), amount: quantity, height, coinbase });
    previous = point;
  }
  return result;
}
export function decodeUndo(raw, block, parent) {
  const value = parseJSON(raw, MAX_UNDO);
  fields(value, ['format', 'block', 'parent', 'removed', 'added', 'ids']);
  need(
    value.format === 1 &&
      digest(value.block) &&
      value.block === block &&
      digest(value.parent) &&
      value.parent === parent,
    'undo-identity',
  );
  need(
    Array.isArray(value.ids) &&
      value.ids.length <= 1024 &&
      value.ids.every(digest) &&
      new Set(value.ids).size === value.ids.length,
    'undo-transactions',
  );
  const removed = coins(value.removed),
    added = coins(value.added);
  need(
    [...removed.keys()].every((point) => !added.has(point)),
    'undo-overlap',
  );
  return { removed, added, ids: value.ids };
}
