// Tauri's side of the first-frame signal (Electron's is in preload.js).
window.bench = { firstFrame: () => window.__TAURI__.core.invoke('first_frame') };
