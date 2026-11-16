import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { spawnSync } from 'node:child_process';
import { privateDir, secureMode } from '../../src/util.mjs';
const dir = path.resolve(process.argv[2] || 'var/wallet-tls');
privateDir(dir);
const openssl =
  process.platform === 'win32' ? 'C:\\Program Files\\Git\\usr\\bin\\openssl.exe' : 'openssl';
const ips = Object.values(os.networkInterfaces())
  .flat()
  .filter((x) => x && x.family === 'IPv4' && !x.internal)
  .map((x) => x.address);
const ca = path.join(dir, 'cairn-local-ca.crt'),
  caKey = path.join(dir, 'cairn-local-ca.key'),
  key = path.join(dir, 'wallet.key'),
  cert = path.join(dir, 'wallet.crt'),
  csr = path.join(dir, 'wallet.csr'),
  ext = path.join(dir, 'extensions.txt');
if (fs.existsSync(ca) || fs.existsSync(key)) {
  throw new Error(
    'Certificate files already exist. Use a new directory to avoid replacing trusted keys.',
  );
}
const run = (args) => {
  const r = spawnSync(openssl, args, { encoding: 'utf8', windowsHide: true });
  if (r.status !== 0) {
    throw new Error(r.stderr || 'Install OpenSSL to generate a local development certificate');
  }
};
run([
  'req',
  '-x509',
  '-newkey',
  'ec',
  '-pkeyopt',
  'ec_paramgen_curve:prime256v1',
  '-nodes',
  '-keyout',
  caKey,
  '-out',
  ca,
  '-sha256',
  '-days',
  '365',
  '-subj',
  '/CN=Cairn Local Development CA',
  '-addext',
  'basicConstraints=critical,CA:TRUE',
  '-addext',
  'keyUsage=critical,keyCertSign,cRLSign',
]);
secureMode(caKey);
run([
  'req',
  '-new',
  '-newkey',
  'ec',
  '-pkeyopt',
  'ec_paramgen_curve:prime256v1',
  '-nodes',
  '-keyout',
  key,
  '-out',
  csr,
  '-subj',
  '/CN=Cairn Wallet Local',
]);
secureMode(key);
fs.writeFileSync(
  ext,
  'basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:localhost,IP:127.0.0.1,IP:::1' +
    ips.map((ip) => ',IP:' + ip).join(',') +
    '\n',
);
run([
  'x509',
  '-req',
  '-in',
  csr,
  '-CA',
  ca,
  '-CAkey',
  caKey,
  '-CAcreateserial',
  '-out',
  cert,
  '-days',
  '90',
  '-sha256',
  '-extfile',
  ext,
]);
console.log(
  JSON.stringify({
    certificate: cert,
    key,
    trustCertificate: ca,
    ips,
    notice: 'Local development only. No operating-system trust settings were changed.',
  }),
);
