import { contextBridge, ipcRenderer } from "electron";
import {
  attachmentIntent,
  externalTerminalAvailable,
} from "./attachment-contract.ts";
import type { PlayBridge } from "./bridge.ts";
import { cliIntent } from "./cli-contract.ts";
import { exportIntent } from "./export-contract.ts";
import { terminalIntent } from "./terminal-contract.ts";
import {
  cancelRun,
  challengeImport,
  fileImport,
  imageImport,
  imageRead,
  request,
  runRequest,
} from "./workspace-contract.ts";

if (process.isMainFrame) {
  const bridge: PlayBridge = {
    exportSelection: (value: unknown) =>
      ipcRenderer.invoke("play:export", exportIntent(value)),
    location: () => ipcRenderer.invoke("play:location"),
    externalTerminalAvailable: externalTerminalAvailable(process.platform),
    attachment: (value: unknown) =>
      ipcRenderer.invoke("play:attachment", attachmentIntent(value)),
    terminal: (value: unknown) =>
      ipcRenderer.invoke("play:terminal", terminalIntent(value)),
    cli: (value: unknown) => ipcRenderer.invoke("play:cli", cliIntent(value)),
    catalog: () => ipcRenderer.invoke("play:catalog"),
    workspace: (value: unknown) =>
      ipcRenderer.invoke("play:workspace", request(value)),
    importChallenge: (value: unknown) =>
      ipcRenderer.invoke("play:import-challenge", challengeImport(value)),
    importImage: (value: unknown) =>
      ipcRenderer.invoke("play:import-image", imageImport(value)),
    importFile: (value: unknown) =>
      ipcRenderer.invoke("play:import-file", fileImport(value)),
    image: (value: unknown) =>
      ipcRenderer.invoke("play:image", imageRead(value)),
    startRun: (value: unknown) =>
      ipcRenderer.invoke("play:start-run", runRequest(value)),
    cancelRun: (value: unknown) =>
      ipcRenderer.invoke("play:cancel-run", cancelRun(value)),
    dirty: (value: unknown) => {
      if (typeof value !== "boolean")
        return Promise.reject(new Error("invalid_command"));
      return ipcRenderer.invoke("play:dirty", value);
    },
  };
  contextBridge.exposeInMainWorld("play", bridge);
}
