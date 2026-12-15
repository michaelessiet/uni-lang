const { contextBridge, ipcRenderer } = require('electron');
const q = new URLSearchParams(location.search);
contextBridge.exposeInMainWorld('bench', {
  config: { mode: q.get('mode'), balls: q.get('balls'), open: q.get('open') === '1' },
  firstFrame: () => ipcRenderer.send('first-frame'),
  print: (line) => ipcRenderer.send('print', line),
  readDoc: () => ipcRenderer.invoke('read-doc'),
});
