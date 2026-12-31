use super::*;
use rustix::{
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    pty, termios,
};
use std::{
    fs::{File, OpenOptions},
    os::unix::{ffi::OsStrExt, net::UnixStream},
    process::{Child, Command as Process, Stdio},
    time::Duration,
};

pub(super) struct Transport {
    pub child: Child,
    pub master: File,
    pub control: UnixStream,
}
fn size(columns: u16, rows: u16) -> termios::Winsize {
    termios::Winsize {
        ws_col: columns,
        ws_row: rows,
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}
fn terminal(columns: u16, rows: u16) -> Result<(File, File)> {
    let dimensions = size(columns, rows);
    let master = pty::openpt(pty::OpenptFlags::RDWR | pty::OpenptFlags::NOCTTY)
        .map_err(|_| "terminal_unavailable")?;
    rustix::io::fcntl_setfd(&master, rustix::io::FdFlags::CLOEXEC)
        .map_err(|_| "terminal_unavailable")?;
    pty::grantpt(&master)
        .and_then(|()| pty::unlockpt(&master))
        .map_err(|_| "terminal_unavailable")?;
    let name = pty::ptsname(&master, Vec::new()).map_err(|_| "terminal_unavailable")?;
    let slave = OpenOptions::new()
        .read(true)
        .write(true)
        .open(std::ffi::OsStr::from_bytes(name.as_bytes()))
        .map_err(|_| "terminal_unavailable")?;
    let mut attributes = termios::tcgetattr(&slave).map_err(|_| "terminal_unavailable")?;
    attributes.make_raw();
    termios::tcsetattr(&slave, termios::OptionalActions::Now, &attributes)
        .map_err(|_| "terminal_unavailable")?;
    termios::tcsetwinsize(&master, dimensions).map_err(|_| "terminal_unavailable")?;
    let flags = fcntl_getfl(&master).map_err(|_| "terminal_unavailable")?;
    fcntl_setfl(&master, flags | OFlags::NONBLOCK).map_err(|_| "terminal_unavailable")?;
    Ok((File::from(master), slave))
}

impl Transport {
    pub fn open(executable: &Path, columns: u16, rows: u16) -> Result<(Self, UnixStream, File)> {
        let (master, slave) = terminal(columns, rows)?;
        let (control, peer) = UnixStream::pair().map_err(|_| "terminal_unavailable")?;
        control
            .set_write_timeout(Some(Duration::from_millis(100)))
            .map_err(|_| "terminal_unavailable")?;
        let reader = control.try_clone().map_err(|_| "terminal_unavailable")?;
        let output = master.try_clone().map_err(|_| "terminal_unavailable")?;
        let mut process = Process::new(executable);
        crate::native::worker_environment(&mut process);
        let child = process
            .arg("--terminal-worker")
            .stdin(Stdio::from(
                slave.try_clone().map_err(|_| "terminal_unavailable")?,
            ))
            .stderr(Stdio::from(slave))
            .stdout(Stdio::from(std::os::fd::OwnedFd::from(peer)))
            .spawn()
            .map_err(|_| "terminal_unavailable")?;

        Ok((
            Self {
                child,
                master,
                control,
            },
            reader,
            output,
        ))
    }
    pub fn resize(&self, columns: u16, rows: u16) -> Result<()> {
        termios::tcsetwinsize(&self.master, size(columns, rows)).map_err(|_| "terminal_closed")
    }
}

impl Drop for Transport {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
