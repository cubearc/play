import assert from "node:assert/strict";
import test from "node:test";
import { externalTerminalAvailable } from "./attachment-contract.ts";
import { nativeFiles } from "./native-files.ts";

test("Linux layout includes an independently verified terminal helper", () => {
  const descriptor = Object.getOwnPropertyDescriptor(process, "platform");
  assert.ok(descriptor);
  try {
    Object.defineProperty(process, "platform", { value: "linux" });
    const files = nativeFiles();
    assert.equal(files.terminal, "play-terminal");
    assert.notEqual(files.terminal, files.worker);
  } finally {
    Object.defineProperty(process, "platform", descriptor);
  }
});

test("Windows uses the verified engine image for isolated worker and terminal launches", () => {
  const descriptor = Object.getOwnPropertyDescriptor(process, "platform");
  assert.ok(descriptor);
  try {
    Object.defineProperty(process, "platform", { value: "win32" });
    const files = nativeFiles();
    assert.equal(files.engine, "play-engine.exe");
    assert.equal(files.worker, files.engine);
    assert.equal(files.terminal, files.engine);
    assert.equal(files.cli, "cube.exe");
  } finally {
    Object.defineProperty(process, "platform", descriptor);
  }
});

test("external CLI leases are only offered where private socket policy exists", () => {
  assert.ok(externalTerminalAvailable("darwin"));
  assert.ok(externalTerminalAvailable("linux"));
  assert.equal(externalTerminalAvailable("win32"), false);
});
