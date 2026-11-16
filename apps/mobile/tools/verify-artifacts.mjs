import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
const directoryIndex = process.argv.indexOf('--dir');
if (directoryIndex >= 0 && !process.argv[directoryIndex + 1]) {
  throw new Error('Missing --dir');
}
const root = process.cwd(),
  environment = JSON.parse(fs.readFileSync('var/mobile-toolchain/environment.json')),
  release = path.resolve(
    directoryIndex >= 0 ? process.argv[directoryIndex + 1] : 'apps/release/mobile/0.3.1',
  ),
  java = path.join(environment.javaHome, 'bin', process.platform === 'win32' ? 'java.exe' : 'java'),
  jar = path.join(environment.javaHome, 'bin', process.platform === 'win32' ? 'jar.exe' : 'jar'),
  bundletool = path.resolve('var/mobile-toolchain/bundletool.jar');
function run(command, args, cwd = root) {
  const result = spawnSync(command, args, {
    cwd,
    encoding: 'utf8',
    windowsHide: true,
    timeout: 120000,
    maxBuffer: 8 * 1024 * 1024,
  });
  if (result.status !== 0) {
    throw Error(result.stdout + result.stderr);
  }
  return result.stdout + result.stderr;
}
const apk = path.join(release, 'Cairn-Wallet-0.3.1-android-debug.apk'),
  bundle = process.argv.includes('--signed')
    ? 'Cairn-Wallet-0.3.1-android-upload.aab'
    : 'Cairn-Wallet-0.3.1-android-unsigned.aab';
if (!fs.existsSync(path.join(release, bundle))) {
  throw Error('Build the explicitly selected release AAB first: ' + bundle);
}
const bundlePath = path.join(release, bundle);
const toolLock = JSON.parse(fs.readFileSync('apps/mobile/bundletool.lock.json'));
if (createHash('sha256').update(fs.readFileSync(bundletool)).digest('hex') !== toolLock.sha256) {
  throw Error('bundletool digest mismatch');
}
const validation = run(java, ['-jar', bundletool, 'validate', '--bundle=' + bundlePath]);
const manifest = run(java, [
  '-jar',
  bundletool,
  'dump',
  'manifest',
  '--bundle=' + bundlePath,
  '--module=base',
]);
for (const value of [
  'package="org.cairn.wallet"',
  'android:versionCode="4"',
  'android:versionName="0.3.1"',
  'android:minSdkVersion="29"',
  'android:targetSdkVersion="36"',
  'android:allowBackup="false"',
  'android:usesCleartextTraffic="false"',
]) {
  if (!manifest.includes(value)) {
    throw Error('Bundle manifest does not contain ' + value);
  }
}
if (
  /android\.permission\.(RECORD_AUDIO|READ_EXTERNAL_STORAGE|WRITE_EXTERNAL_STORAGE|MANAGE_EXTERNAL_STORAGE|ACCESS_FINE_LOCATION)/.test(
    manifest,
  )
) {
  throw Error('Unexpected sensitive permission');
}
const permissions = [...manifest.matchAll(/<uses-permission\b[^>]*android:name="([^"]+)"/g)].map(
  (match) => match[1],
);
const allowedPermissions = new Set([
  'android.permission.INTERNET',
  'android.permission.CAMERA',
  'org.cairn.wallet.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION',
]);
if (
  !permissions.includes('android.permission.CAMERA') ||
  permissions.some((value) => !allowedPermissions.has(value))
) {
  throw Error('Unexpected QR wallet permission set');
}
const entries = run(jar, ['tf', bundlePath]).split(/\r?\n/).filter(Boolean);
if (
  entries.some(
    (file) => /\.(wallet|jks|keystore|p12|pem|key|token)$/.test(file) || file.includes('/.git/'),
  )
) {
  throw Error('Private or development material in bundle');
}
const inspect = path.resolve('var/mobile-artifact-inspect-' + Date.now());
fs.mkdirSync(inspect, { recursive: true });
const dex = entries.filter((file) => /^base\/dex\/classes[0-9]*\.dex$/.test(file));
run(
  jar,
  ['xf', bundlePath, 'base/assets/public/app.js', 'base/assets/public/build.json', ...dex],
  inspect,
);
if (
  !fs
    .readFileSync(path.join(inspect, 'base/assets/public/app.js'))
    .equals(fs.readFileSync('apps/mobile-dist/app.js'))
) {
  throw Error('Bundled UI does not match the reviewed mobile build');
}
const nativePluginPresent = dex.some((file) =>
  fs
    .readFileSync(path.join(inspect, file))
    .includes(Buffer.from('Lorg/cairn/wallet/CairnWalletPlugin;')),
);
if (!nativePluginPresent) {
  throw Error('First-party native plugin is absent');
}
const signature = run(java, [
  '-jar',
  path.join(environment.sdkRoot, 'build-tools/36.0.0/lib/apksigner.jar'),
  'verify',
  '--verbose',
  apk,
]);
const uploadSigned = entries.some((file) => /^META-INF\/[^/]+\.(RSA|DSA|EC)$/.test(file));
if (bundle.includes('-upload.') && !uploadSigned) {
  throw Error('Upload bundle lacks a signing certificate');
}
if (bundle.includes('-unsigned.') && uploadSigned) {
  throw Error('Signed bundle was mislabeled as unsigned');
}
fs.mkdirSync('evidence/mobile', { recursive: true });
let uploadSignatureVerified = false;
if (uploadSigned) {
  const signatureCheck = run(
    path.join(
      environment.javaHome,
      'bin',
      process.platform === 'win32' ? 'jarsigner.exe' : 'jarsigner',
    ),
    ['-J-Duser.language=en', '-J-Duser.country=US', '-verify', '-verbose', '-certs', bundlePath],
  );
  if (!signatureCheck.includes('jar verified.') || signatureCheck.includes('unsigned entries')) {
    throw Error('Upload JAR signature verification did not cover the complete bundle');
  }
  fs.writeFileSync('evidence/mobile/upload-jar-signature.log', signatureCheck);
  uploadSignatureVerified = true;
}
if (process.platform === 'win32') {
  for (const artifact of [apk, bundlePath]) {
    const report = run('powershell.exe', [
      '-NoProfile',
      '-ExecutionPolicy',
      'Bypass',
      '-File',
      path.resolve('tools/artifact-privacy.ps1'),
      '-ArtifactPath',
      artifact,
      ...(process.env.CAIRN_PRIVACY_CONTEXT
        ? ['-ContextFile', process.env.CAIRN_PRIVACY_CONTEXT]
        : []),
    ]);
    fs.mkdirSync('evidence/m14', { recursive: true });
    fs.writeFileSync(
      'evidence/m14/' + path.extname(artifact).slice(1) + '-release-privacy.json',
      report,
    );
  }
}
const artifacts = [apk, bundlePath].map((file) => ({
  file: path.relative(release, file).replaceAll('\\', '/'),
  bytes: fs.statSync(file).size,
  sha256: createHash('sha256').update(fs.readFileSync(file)).digest('hex'),
}));
const result = {
  version: '0.3.1',
  applicationId: 'org.cairn.wallet',
  minSdk: 29,
  targetSdk: 36,
  bundleValidated: true,
  debugApkSignatureVerified: true,
  uploadSigned,
  uploadSignatureVerified,
  nativePluginPresent,
  nativeLibraries: entries.filter((file) => file.endsWith('.so')),
  bundledUiMatches: true,
  physicalDeviceTested: false,
  iosBuilt: false,
  artifacts,
};
fs.mkdirSync('evidence/mobile', { recursive: true });
fs.writeFileSync('evidence/mobile/bundle-manifest.xml', manifest);
fs.writeFileSync('evidence/mobile/bundle-validation.log', validation);
fs.writeFileSync('evidence/mobile/apk-signature.log', signature);
fs.writeFileSync(
  'evidence/mobile/artifact-verification.json',
  JSON.stringify(result, null, 2) + '\n',
);
fs.writeFileSync(
  path.join(release, 'SHA256SUMS'),
  fs
    .readdirSync(release)
    .filter((file) => /\.(apk|aab|zip|tar)$/.test(file))
    .sort()
    .map(
      (file) =>
        createHash('sha256')
          .update(fs.readFileSync(path.join(release, file)))
          .digest('hex') +
        '  ' +
        file,
    )
    .join('\n') + '\n',
);
console.log(JSON.stringify(result));
