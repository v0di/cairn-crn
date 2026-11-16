import fs from 'node:fs';
import path from 'node:path';
import { startNode } from '../../src/node.mjs';
import { rpc } from '../../src/api.mjs';
import { network } from '../../src/consensus.mjs';
import { atomicWrite, stable, need, privateDir } from '../../src/util.mjs';
import { startAccess } from '../../apps/server.mjs';
import { startControl } from './control.mjs';
import { phoneNetwork } from './wifi.mjs';

const root = path.resolve(process.argv[2]);
const config = JSON.parse(fs.readFileSync(path.join(root, 'setup.json'), 'utf8'));
need(config.format === 1 && config.network === 'regtest', 'This launcher supports regtest only');
need(
  Number.isInteger(config.httpPort) &&
    Number.isInteger(config.httpsPort) &&
    config.httpPort >= 1024 &&
    config.httpsPort <= 65535 &&
    config.httpsPort === config.httpPort + 1,
  'Invalid local ports',
);
const ownedDir = path.join(root, 'node');
const dir = path.resolve(config.nodeDirectory || ownedDir);
need(
  process.argv.length === 3 || (process.argv.length === 4 && process.argv[3] === '--gateway-only'),
  'Invalid service arguments',
);
const manageNode = config.manageNode !== false && process.argv[3] !== '--gateway-only';
need(!manageNode || dir === ownedDir, 'Only the setup-owned node may be managed');
const stateFile = path.join(root, 'service.json');
privateDir(root);
let node, browser, phone, stopping, closeControl;
let transport = phoneNetwork(root, config.httpsPort);
const phoneOptions = () => ({ dir, port: config.httpsPort, ...transport });

function writeState() {
  atomicWrite(
    stateFile,
    stable({
      format: 1,
      network: 'regtest',
      pid: process.pid,
      executable: process.execPath,
      running: true,
      started: Date.now(),
      nodeDirectory: dir,
      manageNode,
      control: 1,
      profileDirectory: path.join(root, 'desktop-profile'),
      browserUrl: browser.urls[0],
      phoneUrls: phone.urls,
      phonePairingFile: phone.pairingFile,
      transportVersion: 1,
      phoneMode: transport.mode,
      scope:
        transport.mode === 'wifi'
          ? 'TLS / selected private interface / local subnet only'
          : 'loopback / USB forwarding',
    }),
  );
}

async function stop() {
  if (stopping) {
    return stopping;
  }
  stopping = (async () => {
    closeControl?.();
    await Promise.allSettled([browser?.stop(), phone?.stop()]);
    await node?.stop();
    atomicWrite(
      stateFile,
      stable({
        format: 1,
        network: 'regtest',
        pid: process.pid,
        executable: process.execPath,
        running: false,
        nodeDirectory: dir,
        manageNode,
        stopped: Date.now(),
      }),
    );
  })();
  return stopping;
}
try {
  if (manageNode) {
    node = await startNode(dir, network('regtest'), {
      port: 0,
      rpcPort: 0,
      bind: '127.0.0.1',
      connectOnly: true,
      peers: [],
      onStop: () => {
        void stop().catch((error) => {
          console.error(error.message);
          process.exitCode = 1;
        });
      },
    });
  } else {
    need(
      (await rpc(dir, 'status')).network === 'regtest',
      'Selected existing node must be running regtest',
    );
  }
  browser = await startAccess({
    dir,
    port: config.httpPort,
    bind: '127.0.0.1',
    stateDir: path.join(dir, 'browser-access'),
  });
  phone = await startAccess(phoneOptions());
  closeControl = startControl(root, {
    stop,
    'refresh-phone': async () => {
      need(!stopping, 'Service is stopping');
      const next = phoneNetwork(root, config.httpsPort);
      await phone.stop();
      transport = next;
      phone = await startAccess(phoneOptions());
      writeState();
    },
  });
  writeState();
  console.log(
    stable({
      ready: true,
      network: 'regtest',
      pid: process.pid,
      dataDirectory: root,
      nodeDirectory: dir,
      manageNode,
      browserUrl: browser.urls[0],
    }),
  );
  process.once('SIGINT', () => {
    void stop();
  });
  process.once('SIGTERM', () => {
    void stop();
  });
} catch (error) {
  await stop();
  console.error(error.message);
  process.exitCode = 1;
}
