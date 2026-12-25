// Renders the icons of the client from their marks
// (assets/brand/icon.svg, icon-small.svg): the favicon and the icons of the installed web app
// (web/), the icon of the Windows program (windows/runner/resources/app_icon.ico) and of the macOS
// one (macos/Runner/Assets.xcassets). The Linux archive takes
// web/icons/Icon-512.png (the release script `build.sh`).
//
// The mark is the white check mark of the logo on the green rounded square; up to 32 px the picture
// is assets/brand/icon-small.svg, where the mark is heavier. tool/brand_marks.py makes both. Run after
// they change:
//
//   NODE_PATH=<node_modules with playwright-core> node engine/app/tool/brand_icons.js
//
// The browser library `playwright-core` comes from NODE_PATH (or any node_modules above
// this folder); the browser is the Chrome of the system, CHROME=<path> picks another one.
const fs = require('node:fs');
const path = require('node:path');

let chromium;
try {
  ({ chromium } = require('playwright-core'));
} catch (_) {
  console.error('немає бібліотеки playwright-core: задайте NODE_PATH=<тека node_modules з нею> (npm install playwright-core)');
  process.exit(1);
}

const app = path.join(__dirname, '..');
const read = (p) => fs.readFileSync(path.join(app, p));
const dataUrl = (p) => `data:image/svg+xml;base64,${read(p).toString('base64')}`;
const ground = '#00A046';

const mark = (size) => `assets/brand/${size <= 32 ? 'icon-small' : 'icon'}.svg`;

// [the size, where, whether the square fills the whole picture]
// «full»: a maskable icon (the launcher cuts its own shape out of the middle 80 %) and the icon
// of iOS (it rounds the corners itself) — green edge to edge, the mark at 80 %.
const pictures = [
  [32, 'web/favicon.png', false],
  [192, 'web/icons/Icon-192.png', false],
  [512, 'web/icons/Icon-512.png', false],
  [192, 'web/icons/Icon-maskable-192.png', true],
  [512, 'web/icons/Icon-maskable-512.png', true],
  [180, 'web/icons/apple-touch-icon.png', true],
];

// The sizes of the icon of Windows.
const windows = [16, 24, 32, 48, 64, 128, 256];

// The sizes of the icon of macOS. An icon there takes 824 of 1024 points: the rest is the empty
// margin every icon in the Dock has.
const mac = [16, 32, 64, 128, 256, 512, 1024];
const macScale = 824 / 1024;

const page = (size, full, scale = full ? 0.8 : 1) => `<!DOCTYPE html><html><head><style>
*{margin:0}html,body{width:${size}px;height:${size}px;overflow:hidden;background:${full ? ground : 'transparent'}}
img{display:block;width:${size * scale}px;height:${size * scale}px;margin:${size * (1 - scale) / 2}px}
</style></head><body><img src="${dataUrl(mark(size))}"></body></html>`;

// The browser cut off from the session bus of the desktop (D-Bus), as every
// test Chrome of the repository: no portal, keyring, tray icon or application
// scope. `env` of Playwright replaces the environment, so it is passed whole.
const isolated = (options) =>
  process.platform === 'win32' || process.platform === 'darwin'
    ? options
    : { ...options, env: { ...process.env, DBUS_SESSION_BUS_ADDRESS: 'disabled:' } };

(async () => {
  const browser = await chromium.launch(isolated({
    executablePath: process.env.CHROME || '/usr/bin/google-chrome',
    headless: true,
  }));
  const shoot = async (size, full, out, scale) => {
    const tab = await browser.newPage({ viewport: { width: size, height: size } });
    await tab.setContent(page(size, full, scale));
    await tab.locator('img').evaluate((img) => img.decode());
    await tab.screenshot({ path: out, omitBackground: !full });
    await tab.close();
  };
  for (const [size, out, full] of pictures) {
    await shoot(size, full, path.join(app, out));
    console.log(out, fs.statSync(path.join(app, out)).size, 'B');
  }
  for (const size of mac) {
    const out = `macos/Runner/Assets.xcassets/AppIcon.appiconset/app_icon_${size}.png`;
    await shoot(size, false, path.join(app, out), macScale);
    console.log(out, fs.statSync(path.join(app, out)).size, 'B');
  }
  const layers = [];
  for (const size of windows) {
    const tab = await browser.newPage({ viewport: { width: size, height: size } });
    await tab.setContent(page(size, false));
    await tab.locator('img').evaluate((img) => img.decode());
    layers.push({ size, png: await tab.screenshot({ omitBackground: true }) });
    await tab.close();
  }
  await browser.close();
  const ico = path.join(app, 'windows/runner/resources/app_icon.ico');
  fs.writeFileSync(ico, icoOf(layers));
  console.log('windows/runner/resources/app_icon.ico', fs.statSync(ico).size, 'B');
})();

// An ICO of PNG layers (Windows Vista and later read PNG in every size): the header, an entry
// of 16 bytes per layer, then the PNG files as they are.
function icoOf(layers) {
  const head = Buffer.alloc(6 + 16 * layers.length);
  head.writeUInt16LE(0, 0); // reserved
  head.writeUInt16LE(1, 2); // an icon
  head.writeUInt16LE(layers.length, 4);
  let offset = head.length;
  layers.forEach(({ size, png }, i) => {
    const e = 6 + 16 * i;
    head.writeUInt8(size >= 256 ? 0 : size, e); // 0 — 256
    head.writeUInt8(size >= 256 ? 0 : size, e + 1);
    head.writeUInt8(0, e + 2); // no palette
    head.writeUInt8(0, e + 3);
    head.writeUInt16LE(1, e + 4); // planes
    head.writeUInt16LE(32, e + 6); // bits per pixel
    head.writeUInt32LE(png.length, e + 8);
    head.writeUInt32LE(offset, e + 12);
    offset += png.length;
  });
  return Buffer.concat([head, ...layers.map((l) => l.png)]);
}
