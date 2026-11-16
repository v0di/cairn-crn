import { parseArgs } from 'node:util';
import { resourceLimits, DEFAULT_RESOURCES } from '../src/resources.mjs';
import { atomicWrite, stable, need, decimal } from '../src/util.mjs';
const names = Object.keys(DEFAULT_RESOURCES);
const flags = Object.fromEntries(
  names.map((name) => [name.replace(/[A-Z]/g, (c) => '-' + c.toLowerCase()), name]),
);
const { values } = parseArgs({
  options: {
    out: { type: 'string' },
    ...Object.fromEntries(Object.keys(flags).map((flag) => [flag, { type: 'string' }])),
  },
});
need(values.out, 'required--out');
const requested = {};
for (const [flag, name] of Object.entries(flags)) {
  if (values[flag] !== undefined) {
    requested[name] = Number(decimal(values[flag], 137438953472n));
  }
}
const limits = resourceLimits(requested);
atomicWrite(values.out, stable({ version: 1, limits }), false);
console.log(stable({ file: values.out, version: 1, limits, consensusChange: false }));
