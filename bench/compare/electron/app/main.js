const { app, BrowserWindow, ipcMain } = require('electron');
const path = require('path');

ipcMain.once('first-frame', () => process.stdout.write('FIRST_FRAME\n'));

app.whenReady().then(() => {
  const win = new BrowserWindow({
    width: 400, height: 700, title: 'List', useContentSize: true,
    webPreferences: { preload: path.join(__dirname, 'preload.js') },
  });
  win.setMenu(null);
  win.loadFile(path.join(__dirname, 'index.html'));
});
app.on('window-all-closed', () => app.quit());
