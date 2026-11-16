import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from '@playwright/test';
const root = path.dirname(path.dirname(fileURLToPath(import.meta.url))),
  font = fs
    .readFileSync(
      path.join(
        root,
        '../node_modules/@fontsource-variable/manrope/files/manrope-latin-wght-normal.woff2',
      ),
    )
    .toString('base64');
const browser = await chromium.launch({ headless: true });
try {
  const page = await browser.newPage({
    viewport: { width: 1024, height: 500 },
    deviceScaleFactor: 1,
  });
  await page.setContent(
    `<html><head><style>@font-face{font-family:Manrope;src:url(data:font/woff2;base64,${font})}*{box-sizing:border-box}body{margin:0;background:#f7f8fb;font-family:Manrope;color:#242433}.panel{width:1024px;height:500px;position:relative;overflow:hidden;padding:48px 64px;background:linear-gradient(120deg,#f7f8fb,#f0eafb)}.brand{display:flex;align-items:center;gap:13px;font-size:24px;font-weight:800}.brand svg{width:28px;height:36px;color:#7755df}.title{font-size:67px;font-weight:800;line-height:1.12;letter-spacing:-2.5px;margin:42px 0 22px}.title span{color:#7755df}.caption{font-size:16px;color:#786b88}.chip{display:inline-block;margin-top:25px;font-size:12px;padding:10px 15px;border-radius:30px;background:white;color:#7755df;letter-spacing:1.5px;font-weight:700}.orb{position:absolute;right:64px;top:98px;width:300px;height:300px;background:#7755df;border-radius:86px;transform:rotate(-9deg);box-shadow:20px 30px 60px #7755df22;display:grid;place-items:center}.orb svg{width:173px;height:215px;transform:rotate(9deg);color:white}.ring{position:absolute;right:15px;top:65px;width:400px;height:400px;border:1px solid #d7c9f1;border-radius:50%;transform:rotate(25deg) scaleX(.8)}.ring.two{transform:rotate(-25deg) scaleX(.8);border-style:dashed}</style></head><body><div class="panel"><div class="brand">${mark()}Cairn Wallet</div><div class="title">Your keys.<br><span>Your Cairn.</span></div><div class="caption">Create, receive and sign on your device.</div><div class="chip">YOUR PERSONAL CRN WALLET</div><div class="ring"></div><div class="ring two"></div><div class="orb">${mark()}</div></div></body></html>`,
  );
  await page.evaluate(() => document.fonts.ready);
  await page.screenshot({ path: path.join(root, 'store/assets/play-feature-1024x500.png') });
  console.log('Original 1024x500 Play feature artwork rendered; not a device screenshot');
} finally {
  await browser.close();
}
function mark() {
  return '<svg viewBox="0 0 36 40" fill="currentColor"><path d="M8 33c-4 0-6 2-5 4s6 3 15 3 15-1 15-4-5-4-10-4Zm3-10c-4 0-7 2-6 5s6 3 13 3 12-1 12-4-5-4-10-4Zm3-11c-4 0-7 2-6 5s5 4 10 4 9-2 9-5-5-4-8-4Zm2-11c-3 0-5 2-5 5s3 4 7 4 7-2 7-4-4-5-7-5Z"/></svg>';
}
