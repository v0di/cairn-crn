import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { X509Certificate, createPrivateKey, randomBytes } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { privateIPv4, subnet } from '../../apps/shared/lan.mjs';
import { atomicWrite, privateDir, stable, need } from '../../src/util.mjs';
import { boundedJSON } from './control.mjs';

export function wifiSettings(root, interfaces = os.networkInterfaces()) {
  const file = path.join(root, 'wifi.json');
  if (!fs.existsSync(file)) {
    return null;
  }
  const data = boundedJSON(file, 1024);
  need(data.format === 1 && typeof data.enabled === 'boolean', 'Invalid Wi-Fi configuration.');
  if (!data.enabled) {
    return null;
  }
  need(
    Object.keys(data).sort().join(',') === 'address,enabled,format,prefix',
    'Invalid Wi-Fi fields.',
  );
  need(privateIPv4(data.address), 'Wi-Fi access requires a private IPv4 address.');
  const network = subnet(data.address, data.prefix);
  need(
    Object.values(interfaces)
      .flat()
      .some(
        (item) => item && !item.internal && item.family === 'IPv4' && item.address === data.address,
      ),
    'Wi-Fi address changed. Run Enable Wi-Fi again.',
  );
  return { address: data.address, subnet: network, prefix: data.prefix };
}
function checkedCertificate(file, host) {
  need(fs.statSync(file).size < 16384, 'TLS certificate is too large.');
  const cert = new X509Certificate(fs.readFileSync(file));
  need(
    Date.parse(cert.validFrom) <= Date.now() && Date.parse(cert.validTo) > Date.now() + 60000,
    'Local TLS certificate needs renewal.',
  );
  need(cert.checkIP(host) === host, 'Wi-Fi TLS certificate does not cover this address.');
  return cert;
}
function checkedKey(file, certificate) {
  need(
    fs.existsSync(file) && fs.statSync(file).size < 16384,
    'Wi-Fi TLS key is missing or oversized.',
  );
  const encoded = fs.readFileSync(file);
  try {
    need(
      certificate.checkPrivateKey(createPrivateKey(encoded)),
      'Wi-Fi TLS key does not match its certificate. Run Enable Wi-Fi to repair it.',
    );
  } finally {
    encoded.fill(0);
  }
  return true;
}
export function phoneNetwork(root, port, interfaces) {
  const wifi = wifiSettings(root, interfaces);
  if (!wifi) {
    return {
      mode: 'usb',
      bind: '127.0.0.1',
      endpoint: `https://localhost:${port}`,
      cert: path.join(root, 'tls/wallet.crt'),
      key: path.join(root, 'tls/wallet.key'),
      trustHosts: ['localhost'],
    };
  }
  const cert = path.join(root, 'tls/wifi/wallet.crt'),
    key = path.join(root, 'tls/wifi/wallet.key');
  const leaf = checkedCertificate(cert, wifi.address),
    ca = new X509Certificate(fs.readFileSync(path.join(root, 'tls/cairn-local-ca.crt')));
  need(leaf.verify(ca.publicKey), 'Wi-Fi certificate has a different CA.');
  checkedKey(key, leaf);
  return {
    mode: 'wifi',
    bind: wifi.address,
    remoteSubnet: wifi.subnet,
    endpoint: `https://${wifi.address}:${port}`,
    cert,
    key,
    trustHosts: ['localhost', wifi.address],
  };
}
export function configureWifi(root, address, prefix) {
  need(privateIPv4(address), 'Wi-Fi access requires a private IPv4 address.');
  subnet(address, prefix);
  const interfaces = os.networkInterfaces();
  need(
    Object.values(interfaces)
      .flat()
      .some((item) => item?.family === 'IPv4' && !item.internal && item.address === address),
    'Selected address is not assigned to this computer.',
  );
  const target = path.join(root, 'tls/wifi');
  privateDir(target);
  let usable = false;
  try {
    const certificate = checkedCertificate(path.join(target, 'wallet.crt'), address);
    const authority = new X509Certificate(
      fs.readFileSync(path.join(root, 'tls/cairn-local-ca.crt')),
    );
    need(certificate.verify(authority.publicKey), 'Wi-Fi CA changed.');
    usable = checkedKey(path.join(target, 'wallet.key'), certificate);
  } catch {
    /* Issue a separate leaf with the existing CA. */
  }
  if (!usable) {
    const temporary = fs.mkdtempSync(path.join(target, 'issue-'));
    const key = path.join(temporary, 'wallet.key'),
      csr = path.join(temporary, 'wallet.csr'),
      cert = path.join(temporary, 'wallet.crt'),
      ext = path.join(temporary, 'extensions.txt');
    const openssl =
      process.platform === 'win32' ? 'C:\\Program Files\\Git\\usr\\bin\\openssl.exe' : 'openssl';
    const run = (args) => {
      const result = spawnSync(openssl, args, {
        encoding: 'utf8',
        windowsHide: true,
        timeout: 15000,
      });
      need(
        result.status === 0,
        'Could not issue local Wi-Fi certificate. Inspect the OpenSSL installation.',
      );
    };
    try {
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
        '/CN=Cairn Wi-Fi Wallet',
      ]);
      fs.chmodSync(key, 0o600);
      atomicWrite(
        ext,
        `basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=serverAuth\nsubjectAltName=IP:${address}\n`,
      );
      run([
        'x509',
        '-req',
        '-in',
        csr,
        '-CA',
        path.join(root, 'tls/cairn-local-ca.crt'),
        '-CAkey',
        path.join(root, 'tls/cairn-local-ca.key'),
        '-set_serial',
        '0x' + randomBytes(16).toString('hex'),
        '-out',
        cert,
        '-days',
        '90',
        '-sha256',
        '-extfile',
        ext,
      ]);
      checkedKey(key, checkedCertificate(cert, address));
      atomicWrite(path.join(target, 'wallet.key'), fs.readFileSync(key));
      atomicWrite(path.join(target, 'wallet.crt'), fs.readFileSync(cert));
    } finally {
      for (const file of [key, csr, cert, ext]) {
        if (fs.existsSync(file)) {
          fs.unlinkSync(file);
        }
      }
      fs.rmdirSync(temporary);
    }
  }
  atomicWrite(path.join(root, 'wifi.json'), stable({ format: 1, enabled: true, address, prefix }));
}
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const [method, directory, address, prefix] = process.argv.slice(2),
      root = path.resolve(directory);
    if (method === 'configure') {
      configureWifi(root, address, Number(prefix));
    } else if (method === 'disable') {
      atomicWrite(path.join(root, 'wifi.json'), stable({ format: 1, enabled: false }));
    } else {
      need(method === 'show', 'Unknown Wi-Fi operation.');
    }
    const setup = JSON.parse(fs.readFileSync(path.join(root, 'setup.json')));
    const network = phoneNetwork(root, setup.httpsPort);
    console.log(
      stable({
        mode: network.mode,
        address: network.bind,
        endpoint: network.endpoint,
        subnet: network.remoteSubnet || null,
        trustHosts: network.trustHosts,
        httpsPort: setup.httpsPort,
        nodeStarted: false,
      }),
    );
  } catch (error) {
    console.error(error.message);
    process.exitCode = 1;
  }
}
