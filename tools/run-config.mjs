import fs from 'node:fs';
import { spawn } from 'node:child_process';
import { network, genesis, blockid } from '../src/consensus.mjs';
import { fields, need, hex } from '../src/util.mjs';
import { endpoint } from '../src/p2p.mjs';
const file = process.argv[2];
need(file && fs.statSync(file).size <= 16384, 'configuration-file');
const config = JSON.parse(fs.readFileSync(file, 'utf8'));
fields(config, ['network', 'genesis', 'dir', 'bind', 'port', 'rpcPort', 'allowLocal', 'peers']);
const net = network(config.network);
need(config.genesis === hex(blockid(genesis(net))), 'configuration-genesis');
need(
  typeof config.dir === 'string' &&
    typeof config.bind === 'string' &&
    typeof config.allowLocal === 'boolean',
  'configuration',
);
need(
  Number.isInteger(config.port) &&
    config.port > 0 &&
    config.port <= 65535 &&
    Number.isInteger(config.rpcPort) &&
    config.rpcPort > 0 &&
    config.rpcPort <= 65535,
  'configuration-port',
);
need(Array.isArray(config.peers) && config.peers.length <= 256, 'configuration-peers');
const args = [
  'src/cli.mjs',
  'node',
  'start',
  '--network',
  net.name,
  '--dir',
  config.dir,
  '--bind',
  config.bind,
  '--port',
  String(config.port),
  '--rpc-port',
  String(config.rpcPort),
];
if (config.allowLocal) {
  args.push('--allow-local');
}
for (const peer of config.peers) {
  endpoint(peer, true);
  args.push('--peer', peer);
}
const child = spawn(process.execPath, args, { stdio: 'inherit', windowsHide: true });
process.once('SIGINT', () => child.kill('SIGINT'));
process.once('SIGTERM', () => child.kill('SIGTERM'));
child.once('error', (e) => {
  console.error(e.message);
  process.exitCode = 1;
});
child.once('exit', (code) => {
  process.exitCode = code ?? 1;
});
