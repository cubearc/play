//! Build-only fixture. Use the actual two clean packages, with no synthetic version edits.
import assert from "node:assert/strict";
import { generateKeyPairSync } from "node:crypto";
import { cp, mkdir, readFile, rename, rm } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { inspectDiskImage } from "./disk-image.ts";
import { signManifest } from "./update-metadata.ts";
import { verifyLocalUpdate } from "./verify-update.ts";

const mac = process.platform === "darwin";
const packageDir = mac
  ? `Cube Play-darwin-${process.arch}`
  : process.platform === "win32"
    ? `Cube Play-win32-${process.arch}`
    : `cube-play-linux-${process.arch}`;
const root = resolve("playwright-report/install-fixtures");
const before = join(root, "previous");
const after = join(root, "current");
const current = resolve("desktop-packages", packageDir);
const previous = resolve(
  "../../previous/frontend/desktop-packages",
  packageDir,
);
const app = (dir: string) => (mac ? join(dir, "Cube Play.app") : dir);
const resources = mac ? "Contents/Resources/app" : "resources/app";
const proof = async (dir: string) =>
  JSON.parse(
    await readFile(join(dir, resources, "package-proof.json"), "utf8"),
  );
const original = await proof(app(previous));
const target = await proof(app(current));
assert.equal(original.sourceDirty, false);
assert.equal(target.sourceDirty, false);
assert.notEqual(original.sourceRevision, target.sourceRevision);
assert.equal(original.platform, process.platform);
assert.equal(original.architecture, process.arch);
const artifact = mac
  ? join(
      dirname(current),
      `Cube-Play-${target.appVersion}-darwin-${process.arch}.dmg`,
    )
  : current;
const receipt = JSON.parse(await readFile(`${artifact}.proof.json`, "utf8"));
const now = Date.now();
const metadata = { ...receipt, issuedAt: now, expiresAt: now + 86400000 };
const pair = generateKeyPairSync("ed25519");
const key = pair.publicKey.export({ type: "spki", format: "pem" }).toString();
const sign = (value: unknown) =>
  signManifest(
    value,
    pair.privateKey.export({ type: "pkcs8", format: "pem" }).toString(),
    now,
  );
const document = sign(metadata);
const copy = {
  recursive: true,
  verbatimSymlinks: true,
  force: false,
  errorOnExist: true,
};
await mkdir(dirname(root), { recursive: true });
await mkdir(root, { mode: 0o700 });
await cp(app(previous), before, copy);
const verified = join(root, mac ? "verified.dmg" : "verified");
const verify = (signed: string, publicKey = key) =>
  verifyLocalUpdate(signed, publicKey, artifact, verified, original.appVersion);
await assert.rejects(
  verify(
    document,
    generateKeyPairSync("ed25519")
      .publicKey.export({ type: "spki", format: "pem" })
      .toString(),
  ),
  /invalid_update_signature/,
);
await assert.rejects(
  verify(
    sign({ ...metadata, bundle: { ...target, protocol: target.protocol + 1 } }),
  ),
  /update_protocol_incompatible/,
);
await assert.rejects(
  verify(sign({ ...metadata, sha256: "0".repeat(64) })),
  /update_integrity_failed/,
);
assert.deepEqual(await proof(before), original);
await verify(document);
if (mac) {
  await inspectDiskImage(verified, (application) =>
    cp(application, after, copy),
  );
  await rm(verified);
} else {
  await rename(join(verified, "bundle"), after);
}
assert.deepEqual(await proof(after), target);
await cp(after, join(root, "reinstall"), copy);
