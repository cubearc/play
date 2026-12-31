# Use the Cube terminal

<a id="isolated-cube-terminal"></a>
<a id="private-transport-and-browser-access"></a>
<a id="send-a-computed-result-to-the-lab"></a>
<a id="session-and-resource-boundaries"></a>
<a id="working-directories"></a>

The **Cube terminal** in the Electron preview reads Stage Assets and runs a
selected Pipeline through the same Rust
coordinator used by **Run cell**. Results remain beside their producing cell and
in Run history.

## Run the selected Pipeline

1. Open an Asset's Trail canvas and choose **Toggle Cube terminal** in the title
   bar or Command Palette. Ctrl+Backquote toggles the panel.
2. Check the terminal header: it pins the Exploration, Stage, Trail and Pipeline
   and source Asset revisions from when the session opened.
3. Choose **Insert selected Run**. This inserts `selected`; press Enter to execute.
4. The terminal prints the accepted Run ID and its current state. Type
   `run status ID` with that ID to inspect its recorded result. The cell also
   updates with the result and **Started by: Cube CLI** evidence.

![The native Cube terminal beside a Trail, showing a selected Pipeline Run and its contextual commands.](assets/desktop/context-terminal.png)

![The native Cube terminal on Ubuntu 24.04 ARM64, showing a completed ROT13 Pipeline Run with Hello as its output.](assets/desktop/linux-terminal.png)

The Linux terminal uses the same contextual commands and retained Run evidence.
This capture comes from the actual Electron test with disposable example data.
[Open the Linux capture full size](assets/desktop/linux-terminal.png).

![Cube Play on Windows x64 with the built-in terminal showing a completed Run and its Hello output.](assets/desktop/windows-terminal.png)

In the Windows preview, `run status` shows the output beside the pinned Trail.
[Open the Windows capture full size](assets/desktop/windows-terminal.png).

Each `selected` command creates a separate Run from the pinned selection. Moving
to another Trail does not silently retarget the open terminal. Choose **Reconnect**
to bind the current selection; changing Exploration or Stage opens a fresh session.
A session opened from the notebook without a Trail still supports scoped reads.

## Inspect content and stop work

**Insert Asset** prepares a command for the selected source revision. Press Enter
to inspect it. Type `help` for these contextual commands:

```text
asset show ID --revision N
pipeline show ID --revision N
run status ID
run cancel ID
```

Replace IDs with the relevant local identities. Asset reads stay inside the
attached Stage; Pipeline reads use exact Workspace revisions. `size` reports
actual PTY columns and rows, including after resizing the window. `exit` or
the **Close terminal** (×) control in the panel header ends the session. In a
narrow window, scroll inside the terminal to reach the remaining actions.

Ctrl+C clears the input draft. To cancel accepted work, use `run cancel ID` or the
cell's cancellation action. Closing the terminal does not cancel a Run; the engine
continues supervising it. Explicit application Quit still ends active work under
the application's lifecycle policy.

## Session boundaries

The panel accepts Cube contextual commands, not a system shell: pipes,
redirections, substitutions and arbitrary programs are unavailable. The CLI never
reads the private database or receives source paths. Run execution remains in the
restricted operation worker, using Core's registered contracts rather than a
terminal-specific operation list.

The transcript is temporary and is not saved as investigation evidence. Saved
Runs retain their chosen evidence independently. Reconnect after the five-minute
session limit or 64 entered lines; input/output budgets also close an exhausted
session. A disconnected renderer loses its terminal after ten seconds. Large
replies show a truncation notice; inspect the saved Run in Play for retained data.
The [runtime reference](reference/desktop-runtime.md#interactive-native-pty)
contains exact limits and transport details.

The [platform prerequisites](installation.md#prerequisites) apply to both
the terminal and [Run with Cube CLI](explorations.md#run-a-cell-with-cube-cli).
On Windows x64, use the built-in terminal for interactive commands.

## Use an external terminal

On macOS or Linux, choose **Use external terminal** in the Cube terminal panel.
Play displays a command prefix containing an explicit private context-file path. Paste that
prefix into your terminal and append a contextual command, for example:

```text
cube play --context '/absolute/private/context.json' asset show ASSET_ID --revision 1
cube play --context '/absolute/private/context.json' selected
```

![External terminal connection issued by the Stage notebook, beside the contextual Cube terminal.](assets/desktop/external-terminal.png)

This capture uses a disposable test context that is revoked after the check.
[Open the terminal capture full size](assets/desktop/external-terminal.png).

Use the prefix actually issued by your window: it selects the CLI bundled with
Play, so a global Cube installation is not required. It expires after ten minutes and
pins the Stage and optional selected Run configuration. Switching tabs or closing
that window does not retarget the lease. **Disconnect external terminal** revokes
it; **File → Disconnect External Terminals** revokes all leases. Quitting Play
revokes them too. A fresh lease is required after restart.

The context file authorizes bounded local control commands through a private
socket. It contains a temporary credential: keep it private and do not publish
it with a walkthrough. Cube checks its ownership, permissions and expiry before
connecting. No ambient socket discovery, database access or source-folder grant
is provided. The external terminal itself is your system terminal; Pipeline work
still runs in Play's restricted worker. This attachment requires macOS or Linux.
