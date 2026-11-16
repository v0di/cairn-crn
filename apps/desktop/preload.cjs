const { contextBridge, ipcRenderer } = require('electron');
contextBridge.exposeInMainWorld(
  'cairnDesktop',
  Object.freeze({
    call: (method, params = {}) => ipcRenderer.invoke('cairn:rpc', { method, params }),
    connect: () => ipcRenderer.invoke('cairn:connect'),
    info: () => ipcRenderer.invoke('cairn:info'),
    backup: (data) => ipcRenderer.invoke('cairn:backup', data),
    pairing: () => ipcRenderer.invoke('cairn:pairing'),
    copy: (value) => ipcRenderer.invoke('cairn:copy', value),
  }),
);
