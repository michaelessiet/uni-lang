// The benchmark app in Electron: the shared web app (../web, copied into app/web by the build)
// in one window. The page's mode and options come from the environment (SPEC.md), passed in
// the URL. Prints FIRST_FRAME and `BENCH first_frame_ms=` (since the process started, by the
// kernel's clock) when the page reports its first frame, and the page's other BENCH lines.
const { app, BrowserWindow, ipcMain } = require('electron');
const fs = require('fs');
const path = require('path');

// Milliseconds since this process started: /proc/self/stat's start time (clock ticks since
// boot) against /proc/uptime. Both count in 10 ms steps.
function sinceStart() {
  const stat = fs.readFileSync('/proc/self/stat', 'utf8');
  const start = parseInt(stat.slice(stat.lastIndexOf(')') + 2).split(' ')[19], 10) / 100;
  const up = parseFloat(fs.readFileSync('/proc/uptime', 'utf8').split(' ')[0]);
  return (up - start) * 1000;
}

const env = process.env;
// The first frame of each page load after the first (a reload in dev mode) is printed as
// `BENCH hot_frame_ns=`, the realtime clock, for the hot reload measure.
let frames = 0;
ipcMain.on('first-frame', () => {
  if (frames++ === 0) {
    process.stdout.write(`FIRST_FRAME\nBENCH first_frame_ms=${sinceStart().toFixed(1)}\n`);
  } else {
    const ns = BigInt(Math.round((performance.timeOrigin + performance.now()) * 1000)) * 1000n;
    process.stdout.write(`BENCH hot_frame_ns=${ns}\n`);
  }
});
ipcMain.on('print', (_, line) => process.stdout.write(line + '\n'));
ipcMain.handle('read-doc', () => fs.promises.readFile(env.BENCH_DOC, 'utf8'));

app.whenReady().then(() => {
  const win = new BrowserWindow({
    width: 400, height: 700, title: 'List', useContentSize: true,
    webPreferences: { preload: path.join(__dirname, 'preload.js') },
  });
  win.setMenu(null);
  // Dev mode (BENCH_DEV=1, the app run unpacked with `electron app`): the page comes from
  // ../web/src itself and is loaded again whenever a file there changes, a full reload.
  const dev = env.BENCH_DEV === '1';
  const web = dev ? path.join(__dirname, '..', '..', 'web', 'src') : path.join(__dirname, 'web');
  if (dev) {
    let timer = null;
    fs.watch(web, () => {
      clearTimeout(timer);
      timer = setTimeout(() => win.webContents.reloadIgnoringCache(), 10);
    });
  }
  win.loadFile(path.join(web, 'index.html'), {
    query: { mode: env.BENCH_MODE || 'list', balls: env.BENCH_BALLS || '', open: env.BENCH_OPEN || '' },
  });
});
app.on('window-all-closed', () => app.quit());
