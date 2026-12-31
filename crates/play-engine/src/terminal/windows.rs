//! ConPTY transports interactive bytes. Only the inherited pipes carry CLI frames.
use super::*;
use play_windows_boundary::{Child, Console};
use std::{
    fs::File,
    io::{self, BufReader, Write},
    sync::mpsc::{self, SyncSender},
    thread,
    time::Duration,
};

// ConPTY requires synchronous handles. Keep each writer off the engine thread,
// with one outstanding buffer and the same deadline as the Unix control socket.
struct Pending {
    bytes: Vec<u8>,
    complete: SyncSender<io::Result<()>>,
}
pub(super) struct Writer(SyncSender<Pending>);
impl Writer {
    fn new(mut file: File) -> io::Result<Self> {
        let (send, receive) = mpsc::sync_channel::<Pending>(1);
        thread::Builder::new()
            .name("terminal-write".into())
            .spawn(move || {
                for pending in receive {
                    let result = file.write_all(&pending.bytes);
                    let failed = result.is_err();
                    if pending.complete.send(result).is_err() || failed {
                        break;
                    }
                }
            })?;
        Ok(Self(send))
    }
}
impl Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let (complete, wait) = mpsc::sync_channel(1);
        self.0
            .try_send(Pending {
                bytes: bytes.to_vec(),
                complete,
            })
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        wait.recv_timeout(Duration::from_millis(100))
            .map_err(|_| io::ErrorKind::TimedOut)??;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) struct Transport {
    pub child: Child,
    pub master: Writer,
    pub control: Writer,
    console: Console,
}
impl Transport {
    pub fn open(executable: &Path, columns: u16, rows: u16) -> Result<(Self, File, File)> {
        let (console, input, output) =
            Console::open(columns, rows).map_err(|_| "terminal_unavailable")?;
        let mut child = Child::terminal(executable, crate::native::windows_limits(), &console)
            .map_err(|_| "native_policy_unavailable")?;
        let reader = child.stdout.take().ok_or("terminal_unavailable")?;
        let control = Writer::new(child.stdin.take().ok_or("terminal_unavailable")?)
            .map_err(|_| "terminal_unavailable")?;
        let master = Writer::new(input).map_err(|_| "terminal_unavailable")?;
        Ok((
            Self {
                child,
                master,
                control,
                console,
            },
            reader,
            output,
        ))
    }
    pub fn resize(&self, columns: u16, rows: u16) -> Result<()> {
        self.console
            .resize(columns, rows)
            .map_err(|_| "terminal_closed")
    }
}

pub(super) fn worker() -> Result<()> {
    use cube_core::errors::{ErrorCode, OperationError};
    use play_windows_boundary::{screen_size, terminal_io};
    crate::native::restrict()?;
    let (input, mut output) = terminal_io().map_err(|_| "terminal_unavailable")?;
    let screen = output.try_clone().map_err(|_| "terminal_unavailable")?;
    cube_cli::play::run_session_with_io(
        BufReader::new(io::stdin()),
        io::stdout(),
        input,
        &mut output,
        || screen_size(&screen).map_err(|_| OperationError::new(ErrorCode::Io, "terminal_closed")),
        || crate::native::seal_threads().map_err(|code| OperationError::new(ErrorCode::Io, code)),
    )
    .map_err(|_| "terminal_failed")
}
