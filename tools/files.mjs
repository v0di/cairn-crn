import fs from 'node:fs';
import path from 'node:path';
export function sourceFiles(root = '.') {
  const names = fs
    .readdirSync(root)
    .filter(
      (n) =>
        n.endsWith('.md') ||
        [
          'LICENSE',
          'package.json',
          'package-lock.json',
          '.node-version',
          '.gitignore',
          '.gitattributes',
          '.prettierrc.json',
          '.prettierignore',
          'eslint.config.mjs',
          'SBOM.json',
          'RUNTIME_SBOM.json',
          'NODE_RUNTIME.lock.json',
          'REVIEWED_FILES.json',
        ].includes(n),
    );
  function walk(dir) {
    for (const e of fs.readdirSync(path.join(root, dir), { withFileTypes: true })) {
      const p = dir + '/' + e.name;
      if (
        [
          'local.properties',
          'owner-release-config.json',
          'signing.properties',
          'key.properties',
        ].includes(e.name) ||
        p.startsWith('apps/mobile/android/app/src/main/assets') ||
        p.startsWith('apps/mobile/ios/App/App/public') ||
        [
          'apps/mobile/ios/App/App/capacitor.config.json',
          'apps/mobile/ios/App/App/config.xml',
          'apps/mobile/android/app/src/main/res/xml/config.xml',
        ].includes(p)
      ) {
        continue;
      }
      if (e.isSymbolicLink()) {
        throw new Error('release source symlink:' + p);
      }
      if (e.isDirectory()) {
        if (
          ![
            'node_modules',
            'dist',
            'mobile-dist',
            'release',
            'test-results',
            'playwright-report',
            'build',
            '.gradle',
            '.build',
            'DerivedData',
            'xcuserdata',
            'capacitor-cordova-android-plugins',
            'capacitor-cordova-ios-plugins',
          ].includes(e.name)
        ) {
          walk(p);
        }
      } else {
        names.push(p);
      }
    }
  }
  for (const name of names) {
    if (fs.lstatSync(path.join(root, name)).isSymbolicLink()) {
      throw new Error('release root symlink:' + name);
    }
  }
  for (const dir of ['src', 'test', 'tools', 'fuzz', 'configs', '.github', 'apps']) {
    if (fs.existsSync(path.join(root, dir))) {
      walk(dir);
    }
  }
  for (const name of names) {
    if (
      [
        'pairing.json',
        'sessions.json',
        'wifi.json',
        'service.json',
        'connection.json',
        'control.token',
        'control.request.json',
        'control.response.json',
      ].includes(path.basename(name).toLowerCase()) ||
      /^\.env(?:$|\.)/i.test(path.basename(name))
    ) {
      throw new Error('private material in release allowlist:' + name);
    }
    if (
      /\.(wallet|sqlite(?:3)?(?:-wal|-shm|-journal)?|db(?:-wal|-shm|-journal)?|token|pem|key|crt|cer|der|p8|p12|pfx|jks|keystore|mobileprovision)$/i.test(
        name,
      )
    ) {
      throw new Error('private material in release allowlist:' + name);
    }
  }
  return names.sort();
}
