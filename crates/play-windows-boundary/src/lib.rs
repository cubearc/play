//! The only owner of Win32 FFI; the engine keeps `unsafe_code = forbid`.
//! No Core algorithm, domain storage, renderer authority or network permission lives here.
#[cfg(windows)]
mod console;
#[cfg(windows)]
mod environment;
#[cfg(windows)]
mod handles;
#[cfg(windows)]
mod monitor;
#[cfg(windows)]
mod process;
#[cfg(windows)]
mod profile;
#[cfg(windows)]
mod verify;
#[cfg(windows)]
pub use process::{Child, Executable, Limits};
#[cfg(windows)]
pub use verify::current;

#[cfg(windows)]
pub use monitor::BudgetFailure;

#[cfg(windows)]
pub use console::{Console, screen_size, terminal_io};
#[cfg(any(test, windows))]
mod staging;

#[cfg(windows)]
fn staging_root() -> std::io::Result<std::path::PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
    let local = OsString::from_wide(&environment::local_app_data()?);
    Ok(PathBuf::from(local).join("CubeArc.Play.Hosts"))
}

/// Best effort after the IPC handshake. A busy lease stays for a later start.
#[cfg(windows)]
pub fn recover_staging() {
    if let Ok(root) = staging_root() {
        // A busy profile cannot delay the session handshake or the first command.
        let _ = std::thread::Builder::new()
            .name("play-staging-recovery".into())
            .spawn(move || staging::recover(&root, profile::delete));
    }
}
