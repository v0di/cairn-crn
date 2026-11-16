import fs from 'node:fs';
import path from 'node:path';
import https from 'node:https';
import { rpc } from '../../src/api.mjs';
import { need } from '../../src/util.mjs';
import { phoneNetwork } from './wifi.mjs';
const root = path.resolve(process.argv[2]);
const config = JSON.parse(fs.readFileSync(path.join(root, 'setup.json')));
const state = JSON.parse(fs.readFileSync(path.join(root, 'service.json')));
const dir = config.nodeDirectory || path.join(root, 'node');
need(state.nodeDirectory === dir && state.running, 'Gateway connection differs from setup');
const status = await rpc(dir, 'status');
need(status.network === 'regtest', 'Unexpected network');
const peers = await rpc(dir, 'peers');
need(Array.isArray(peers.connections), 'Unexpected peer status');
if (config.manageNode !== false) {
  need(peers.connections.length === 0, 'Setup-owned node is not isolated');
}
const browser = await fetch(state.browserUrl + '/api/session', {
  signal: AbortSignal.timeout(5000),
});
need(browser.status === 200, 'Browser gateway unavailable');
const transport = phoneNetwork(root, config.httpsPort);
const tls = await new Promise((resolve, reject) => {
  const request = https.get(
    {
      hostname: transport.bind,
      port: config.httpsPort,
      path: '/api/session',
      ca: fs.readFileSync(path.join(root, 'tls/cairn-local-ca.crt')),
      rejectUnauthorized: true,
      minVersion: 'TLSv1.3',
      timeout: 5000,
    },
    (response) => {
      response.resume();
      response.once('end', () =>
        resolve({ status: response.statusCode, protocol: response.socket?.getProtocol() }),
      );
    },
  );
  request.once('error', reject);
  request.once('timeout', () => request.destroy(new Error('TLS probe timed out')));
});
need(tls.status === 200, 'TLS gateway unavailable');
console.log(
  JSON.stringify(
    {
      network: status.network,
      height: status.height,
      nodeDirectory: dir,
      managesNode: config.manageNode !== false,
      peerCount: peers.connections.length,
      browserGateway: browser.status,
      tlsGateway: tls.status,
      tlsCertificateVerified: true,
      phoneMode: transport.mode,
      phoneEndpoint: transport.endpoint,
      browserUrl: state.browserUrl,
      dataDirectory: root,
      walletCreation: 'user completes locally in the app',
    },
    null,
    2,
  ),
);
