# Qualify desktop preview packages

<a id="qualify-a-macos-preview-package"></a>

The Mac packager produces a standalone application, a read-only DMG with an
Applications shortcut and a `.dmg.proof.json` receipt. The receipt records SHA-256,
size, architecture, clean/dirty source identity, component versions, protocol,
storage generation, schema and native binary digests. An occupied output is never
replaced. Preview packaging does not select an Apple certificate or notarize code.

Windows and Linux produce portable directories and an adjacent
`<directory>.proof.json` receipt. Keep the receipt outside the package.
The directory hash covers ordered relative names, file types, sizes, contents
and Unix executable bits. It excludes ownership and setuid privileges.
Configure the [Linux sandbox helper](../installation.md#build-a-standalone-preview-bundle)
on a trusted installed copy before opening it.

## Verify an offline test update

The build-only delivery tool signs the receipt with an explicitly supplied
Ed25519 key. This is a **local-test** channel, separate from Apple publisher
signing. It has no network feed, background check, stored trust key or automatic
installation. Obtain the public key through a trusted channel and compare its
fingerprint independently. A key delivered by the same untrusted source as the
package does not establish trust.

From `frontend`, after a clean reviewed build and package:

```sh
npm run desktop:delivery -- sign /path/to/package.dmg.proof.json /private/path/test-private.pem /path/to/test-update.json
npm run desktop:delivery -- verify /path/to/test-update.json /trusted/path/test-public.pem /path/to/package.dmg /path/to/new-verified.dmg 0.2.0
```

For Windows or Linux, use the same commands with the directory receipt,
the whole portable directory instead of the DMG, and an unused destination
directory. For example, in a Linux x64 checkout with version 0.3.0 installed:

```sh
npm run desktop:delivery -- sign desktop-packages/cube-play-linux-x64.proof.json /private/path/test-private.pem /path/to/test-update.json
npm run desktop:delivery -- verify /path/to/test-update.json /trusted/path/test-public.pem desktop-packages/cube-play-linux-x64 /path/to/verified 0.3.0
```

Use only the returned `verifiedCopy` after successful verification. The tool
reserves a private directory, stages at most 2 GiB and 8,192 entries to depth 24,
rejects symbolic links and special files and verifies the exact signed tree
and native component digests before naming the result `bundle`. An interrupted
process can leave a partial staging directory. Discard that directory and
start again with a new destination. No installed application is overwritten.

The final argument is the **installed app version**, read from its package proof.
Signing refuses dirty source receipts. Verification checks Ed25519 before
interpreting package metadata, enforces a newer version and matching architecture,
requires the current storage generation/schema, and rejects expired metadata.
The signature binds the exact artifact hash and complete bundle identity.

On macOS the verifier copies at most 512 MiB into private temporary storage, checks exact
size/hash, mounts that same copy read-only, checks its actual package/protocol
identity and all native digests, and verifies the sandbox helper signatures.
Only then does it publish a verified DMG at a new filename. Occupied outputs are
preserved. Invalid signatures, interrupted copies, corrupt bytes and mismatches
leave no verified output. It sends no source files or credentials anywhere.

Open the verified copy and follow [manual installation](../installation.md#install-replace-or-remove-the-mac-preview).
Quit and save drafts first; accepted active Runs are cancelled and reaped by the
normal Quit path, leaving truthful history. Keep the prior application for manual
recovery. Verification does not replace a running application or rewrite stores.

## Run the actual package checks

```sh
npm run desktop:delivery-test
```

Run this from `frontend` after `desktop:package`. `PLAY_DMG_FIXTURE` can point at
another real host DMG with its identity receipt. The test creates ephemeral
signing keys and verifies the real package, occupied output, a wrong key,
truncated/corrupt artifacts, equal-version rejection and incompatible storage.
It does not fake an older installed app or establish automatic handover.
The macOS CI runs this check against its exact built package.

## Test replacement and recovery

The [installed preview workflow](../../.github/workflows/ci.yml) builds the
[previous 0.3.0 source](https://github.com/cubearc/play/commit/126dfe64cf11f54af7aec49321fff3c32d7e3da8)
and the current preview beside the same pinned Cube checkout. The
`desktop:prepare-install` script uses a fresh disposable key and tests rejection
of a foreign key, a mismatched protocol and a wrong artifact digest before it
creates disposable installation copies. On macOS it mounts the verified DMG.
On Linux CI configures Chromium isolation in each copy before launch.

`desktop:install-test` checks the desktop discovery protocol and a real saved
Run, two independent Explorations, a selected Solution and unchanged imported
source bytes through manual replacement, rollback, removal and reinstallation.
The test records both package proofs. It closes each app before switching
versions. It provides no evidence of an automatic update on a live channel.

The supported automatic macOS updater requires an appropriately signed app.
Publisher signing, notarization, production feeds and automatic handover remain
unavailable without the delivery credentials. See the official
[Electron update contract](https://www.electronjs.org/docs/latest/api/auto-updater).
