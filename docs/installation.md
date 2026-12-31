# Run the Electron source preview

<a id="install-cube-play-from-source"></a>

Build the current desktop preview from trusted Cube and Play checkouts side by
side. The notebook and its interactive terminal require the native isolation
features below. Play refuses execution if it cannot apply the required policy.
There is no release-supported signed installer or automatic updater yet.

## Prerequisites

- The Rust toolchain in `rust-toolchain.toml`, installed through rustup.
- Node.js from `frontend/.nvmrc` and npm; the package minimum is Node 24.15.
- Cube 0.18.0 sources at `../cube`, matching Play's dependency and the reviewed
  Core revision in [CI](../.github/workflows/ci.yml).
- On Windows x64, use the MSVC Rust toolchain with Visual Studio C++ Build Tools
  and the Windows SDK. The [native terminal](reference/desktop-runtime.md#interactive-native-pty)
  requires ConPTY, AppContainer and Job Objects. Use **Toggle Cube terminal** in
  Play. Connecting a separate Windows terminal with `--context` is unavailable.
- On macOS, install Xcode Command Line Tools, including the local `codesign` tool.
- On Linux, an active graphical session and Electron/Chromium runtime libraries.
  Ubuntu 24.04 x64/ARM64 is tested. Chromium must have a usable OS sandbox;
  never launch with `--no-sandbox`. See [Linux validation](development.md#validate-linux-electron)
  for the tested sandbox-helper setup.

Ensure `cargo` and `rustc` resolve to rustup, and Node matches `frontend/.nvmrc`;
a separate system Rust/Node installation may take precedence in your PATH.

Docker, Compose and WSL are not application prerequisites. Installation downloads
npm dependencies, Electron and Rust dependencies as needed.

## Build and open

From the Play repository root:

```sh
npm ci --prefix frontend
npm run desktop:build --prefix frontend
npm run desktop:proof --prefix frontend
```

The build compiles the renderer, preload and Rust engine, and prepares the local
native helper. The last command opens **Cube Play**. Create a Workspace in the
welcome screen; an empty checkout does not contain a sample investigation.
Continue with [your first notebook](getting-started.md).

![Electron notebook on Ubuntu 24.04 showing an image and its caption in one Block.](assets/desktop/linux-notebook.png)

The actual Linux Electron notebook, captured by the native UI test with disposable
example data. [Open full size](assets/desktop/linux-notebook.png).

## Build a standalone preview bundle

After the source build, create a bundle for the current host and architecture:

```sh
npm run desktop:package --prefix frontend
```

The command places **Cube Play** under `frontend/desktop-packages/`.
On Windows x64, keep the entire `Cube Play-win32-x64` directory together and
open `cube-play.exe`. The portable preview is unsigned. macOS produces an
application bundle, a read-only `.dmg` and a SHA-256 identity receipt. Linux
produces a directory containing `cube-play`. The package contains Electron, the Rust engine,
Cube CLI and the verified native helpers. Running it does not require Cargo, npm,
Docker or the source checkout. Linux still needs the OS libraries and Chromium
sandbox support described above; missing enforcement remains an error.

On Windows and Linux the adjacent `.proof.json` file supports
[offline test-channel verification](reference/desktop-delivery.md#verify-an-offline-test-update).
Save edits and quit before installing a verified directory at a new location.
Keep the previous installation until the new app reopens your work. To roll back,
quit and open the previous compatible installation. Remove only the application
directory when uninstalling. Keep the user profile and original sources.

The Linux preview omits Rust debug symbols from the engine, worker, terminal
and CLI to keep the bundle within the verifier's 2 GiB limit. Debug assertions
and worker limits stay enabled.

On Linux, keep the `cube-play-linux-*` directory in a path without spaces. The
setuid Chromium sandbox helper [truncates executable paths containing spaces](https://github.com/electron/electron/issues/21309);
the package builder rejects such an output path. Keep the sandbox enabled and
choose a suitable location, such as `/opt/cube-play`.

If the system uses the setuid helper, configure it inside the copied bundle,
not only inside the source installation. For a bundle copied to `/opt/cube-play`:

```sh
sudo chown root:root /opt/cube-play/chrome-sandbox
sudo chmod 4755 /opt/cube-play/chrome-sandbox
/opt/cube-play/cube-play
```

A populated output is preserved. Choose another output directory as a trailing
argument when creating another preview. `package-proof.json` inside the app records
the source revision/dirty state, exact component versions and native binary digests.
Only compiled runtime files are staged; build tooling, test probes and private
Workspace data are excluded. Private data stays in the normal app profile.

## Install, replace or remove the Mac preview

Open the `.dmg` and copy **Cube Play.app** to Applications. Quit Cube Play before
replacing an installed copy; closing its window can leave the engine running.
After copying, eject the disk image and open the app from Applications.

To replace the preview, quit it and keep the previous app until the replacement
opens your saved work. If the replacement fails, quit it and restore that copy.
Private Workspaces remain in the normal profile, outside the application bundle.
Removing **Cube Play.app** removes the application; it does not delete this profile
or your authorized source folders. Reinstalling the same compatible preview
reopens retained work. Unsupported stores are refused without conversion.

This is a local qualification installer with no Apple publisher signing or
notarization. For an offline signed test-channel check before
manual replacement, see [Desktop delivery qualification](reference/desktop-delivery.md).


Use **Quit** to end the app. Closing a window on macOS can leave the app and its
engine alive; closing a canvas does not cancel its Run. Save reasoning before
quitting. [Resume saved work](persistence.md) explains what survives restart.

These commands run a development build from the checkout, not an installed
release. Local helper signing does not establish publisher signing or
notarization. See [native execution](reference/desktop-runtime.md) for exact
platform boundaries, or [Development](development.md) to validate the build.
