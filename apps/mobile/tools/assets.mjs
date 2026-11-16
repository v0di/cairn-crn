import fs from 'node:fs';
import path from 'node:path';
import { deflateSync } from 'node:zlib';
import { fileURLToPath } from 'node:url';
const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const crc32 = (data) => {
  let crc = 0xffffffff;
  for (const value of data) {
    crc ^= value;
    for (let n = 0; n < 8; n++) {
      crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
    }
  }
  return (crc ^ 0xffffffff) >>> 0;
};
const chunk = (type, data) => {
  const name = Buffer.from(type),
    length = Buffer.alloc(4),
    crc = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  crc.writeUInt32BE(crc32(Buffer.concat([name, data])));
  return Buffer.concat([length, name, data, crc]);
};
function icon(size, alpha = false) {
  const channels = alpha ? 4 : 3;
  const raw = Buffer.alloc((size * channels + 1) * size);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const px = (x / size) * 64,
        py = (y / size) * 64,
        white = [
          [32, 49, 20, 7],
          [33, 37, 16, 6],
          [31, 26, 12, 5],
          [33, 16, 8, 5],
        ].some(([cx, cy, rx, ry]) => ((px - cx) / rx) ** 2 + ((py - cy) / ry) ** 2 <= 1),
        offset = y * (size * channels + 1) + 1 + x * channels;
      raw[offset] = white ? 255 : 119;
      raw[offset + 1] = white ? 255 : 85;
      raw[offset + 2] = white ? 255 : 223;
      if (alpha) {
        raw[offset + 3] = 255;
      }
    }
  }
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size);
  header.writeUInt32BE(size, 4);
  header[8] = 8;
  header[9] = alpha ? 6 : 2; // Flat App Store icons use RGB; Play icons require RGBA.
  return Buffer.concat([
    Buffer.from('89504e470d0a1a0a', 'hex'),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}
const resources = path.join(root, 'android/app/src/main/res');
const vector =
  '<?xml version="1.0" encoding="utf-8"?><vector xmlns:android="http://schemas.android.com/apk/res/android" android:width="108dp" android:height="108dp" android:viewportWidth="64" android:viewportHeight="64"><path android:fillColor="#ffffff" android:pathData="M12,49a20,7 0,1 0,40 0a20,7 0,1 0,-40 0M17,37a16,6 0,1 0,32 0a16,6 0,1 0,-32 0M19,26a12,5 0,1 0,24 0a12,5 0,1 0,-24 0M25,16a8,5 0,1 0,16 0a8,5 0,1 0,-16 0"/></vector>';
fs.writeFileSync(path.join(resources, 'drawable/cairn_launcher_foreground.xml'), vector);
fs.writeFileSync(
  path.join(resources, 'values/ic_launcher_background.xml'),
  '<?xml version="1.0" encoding="utf-8"?><resources><color name="ic_launcher_background">#7755df</color></resources>',
);
fs.mkdirSync(path.join(resources, 'mipmap-anydpi'), { recursive: true });
fs.writeFileSync(
  path.join(resources, 'mipmap-anydpi/ic_launcher.xml'),
  '<?xml version="1.0" encoding="utf-8"?><adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android"><background android:drawable="@color/ic_launcher_background"/><foreground android:drawable="@drawable/cairn_launcher_foreground"/><monochrome android:drawable="@drawable/cairn_launcher_foreground"/></adaptive-icon>',
);
const appIcon = path.join(root, 'ios/App/App/Assets.xcassets/AppIcon.appiconset');
fs.writeFileSync(path.join(appIcon, 'AppIcon-512@2x.png'), icon(1024));
fs.writeFileSync(
  path.join(appIcon, 'Contents.json'),
  JSON.stringify(
    {
      images: [
        { filename: 'AppIcon-512@2x.png', idiom: 'universal', platform: 'ios', size: '1024x1024' },
      ],
      info: { author: 'xcode', version: 1 },
    },
    null,
    2,
  ) + '\n',
);
const store = path.join(root, 'store/assets');
fs.mkdirSync(store, { recursive: true });
fs.writeFileSync(path.join(store, 'app-icon-1024.png'), icon(1024));
fs.writeFileSync(path.join(store, 'play-icon-512.png'), icon(512, true));
let styles = fs.readFileSync(path.join(resources, 'values/styles.xml'), 'utf8');
styles = styles.replace(
  '<item name="android:background">@drawable/splash</item>',
  '<item name="windowSplashScreenBackground">#7755df</item><item name="windowSplashScreenAnimatedIcon">@drawable/cairn_launcher_foreground</item><item name="postSplashScreenTheme">@style/AppTheme.NoActionBar</item>',
);
fs.writeFileSync(path.join(resources, 'values/styles.xml'), styles);
console.log(JSON.stringify({ androidIcons: true, iosIcon: true, storeIcons: true }));
