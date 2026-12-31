import assert from "node:assert/strict";
import {
  mkdir,
  mkdtemp,
  readFile,
  rename,
  rm,
  symlink,
  writeFile,
} from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { portableTree } from "./portable.ts";

test("portable identity covers file names, contents and the bounded staged copy", async () => {
  const root = await mkdtemp(join(tmpdir(), "play-portable-"));
  try {
    const input = join(root, "app"),
      output = join(root, "copy");
    await mkdir(input);
    await mkdir(output);
    await mkdir(join(input, "resources"));
    const helper = join(input, "resources", "helper");
    await writeFile(helper, "original");
    const expected = await portableTree(input);
    assert.equal(expected.size, 8);
    assert.deepEqual(await portableTree(input, output, 8), expected);
    assert.deepEqual(await portableTree(output), expected);
    await assert.rejects(portableTree(input, output), /EEXIST/);
    await assert.rejects(
      portableTree(input, undefined, 7),
      /package_size_limit/,
    );
    await writeFile(helper, "modified");
    assert.notEqual((await portableTree(input)).sha256, expected.sha256);
    await writeFile(helper, "original");
    await rename(helper, join(input, "resources", "other"));
    assert.notEqual((await portableTree(input)).sha256, expected.sha256);
    assert.equal(
      await readFile(join(output, "resources", "helper"), "utf8"),
      "original",
    );
    await symlink(
      output,
      join(input, "redirect"),
      process.platform === "win32" ? "junction" : "dir",
    );
    await assert.rejects(portableTree(input), /invalid_package_entry/);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("a portable receipt cannot authorize another OS or an incompatible protocol", async () => {
  const { generateKeyPairSync } = await import("node:crypto");
  const { signManifest } = await import("./update-metadata.ts");
  const { verifyLocalUpdate } = await import("./verify-update.ts");
  const { contract } = await import("./contract.ts");
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const key = publicKey.export({ type: "spki", format: "pem" }).toString();
  const now = Date.now();
  const verify = (platform: string) => {
    const signed = signManifest(
      {
        format: "cube-play.preview-package",
        formatVersion: 1,
        channel: "local-test",
        artifact:
          platform === "darwin"
            ? "update.dmg"
            : `Cube-Play-0.3.1-${platform}-${process.arch}.bundle`,
        size: 1,
        sha256: "d".repeat(64),
        issuedAt: now,
        expiresAt: now + 86400000,
        bundle: {
          distribution: "local_preview",
          publisherSigning: "absent",
          platform,
          architecture: process.arch,
          appVersion: "0.3.1",
          engineVersion: contract.engine,
          protocol: contract.protocol + 1,
          storageGeneration: contract.storage_generation,
          schemaVersion: contract.schema_version,
          sourceRevision: "a".repeat(40),
          sourceDirty: false,
          native: { engine: "f".repeat(64) },
        },
      },
      privateKey.export({ type: "pkcs8", format: "pem" }).toString(),
    );
    return verifyLocalUpdate(signed, key, "missing", "unused", "0.3.0");
  };
  await assert.rejects(
    verify(process.platform === "win32" ? "linux" : "win32"),
    /update_platform_unavailable/,
  );
  await assert.rejects(
    verify(process.platform),
    /update_protocol_incompatible/,
  );
});
