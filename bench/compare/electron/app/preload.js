const { contextBridge, ipcRenderer } = require('electron');
contextBridge.exposeInMainWorld('bench', { firstFrame: () => ipcRenderer.send('first-frame') });
