# Native terminal boundary

<a id="private-transport-and-browser-access"></a>
<a id="session-and-resource-boundaries"></a>
<a id="terminal-resource-and-transport-boundaries"></a>

The built-in terminal uses a native PTY on macOS and Linux and ConPTY on
Windows x64. Private control channels carry the contextual requests and
responses. The [session limits](desktop-runtime.md#interactive-native-pty)
apply across these platforms. External connections require macOS or Linux.

- [Native process and CLI contract](desktop-runtime.md)
- [Use the Cube terminal](../terminal.md)
