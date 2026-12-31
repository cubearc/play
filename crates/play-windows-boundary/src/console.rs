//! ConPTY carries terminal bytes only. The two inherited standard pipes remain
//! dedicated to the versioned control protocol.
use crate::{
    handles::{checked, owned, raw, wide},
    process::pipe,
};
use std::{fs::File, io, mem::size_of, os::windows::io::AsRawHandle, ptr};
use windows_sys::Win32::{
    Foundation::{GENERIC_READ, GENERIC_WRITE},
    Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
    System::{
        Console::*,
        Threading::{
            LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
            UpdateProcThreadAttribute,
        },
    },
};

fn dimensions(columns: u16, rows: u16) -> io::Result<COORD> {
    let positive = |value: u16| {
        i16::try_from(value)
            .ok()
            .filter(|v| *v > 0)
            .ok_or_else(|| io::Error::other("invalid console dimensions"))
    };
    Ok(COORD {
        X: positive(columns)?,
        Y: positive(rows)?,
    })
}
fn succeeded(status: i32) -> io::Result<()> {
    if status < 0 {
        Err(io::Error::other(format!("ConPTY HRESULT {status:#x}")))
    } else {
        Ok(())
    }
}

/// Sole owner of a pseudoconsole. Its host pipes must be serviced independently.
pub struct Console(HPCON);
impl Console {
    pub fn open(columns: u16, rows: u16) -> io::Result<(Self, File, File)> {
        let size = dimensions(columns, rows)?;
        let (input, writer) = pipe(false)?;
        let (reader, output) = pipe(false)?;
        let mut console = 0;
        // SAFETY: live synchronous endpoints and a writable handle output.
        // ConPTY duplicates the endpoints before their local owners drop.
        succeeded(unsafe {
            CreatePseudoConsole(size, raw(&input), raw(&output), 0, &mut console)
        })?;
        Ok((Self(console), File::from(writer), File::from(reader)))
    }

    pub(crate) fn attach(&self, list: LPPROC_THREAD_ATTRIBUTE_LIST) -> io::Result<()> {
        // SAFETY: the launcher's initialized attribute list has a reserved slot.
        // Win32 expects the HPCON value itself, kept live through process creation.
        checked(unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                self.0 as *const _,
                size_of::<HPCON>(),
                ptr::null_mut(),
                ptr::null(),
            )
        })
    }
    pub fn resize(&self, columns: u16, rows: u16) -> io::Result<()> {
        let size = dimensions(columns, rows)?;
        // SAFETY: the console remains owned throughout the resize.
        succeeded(unsafe { ResizePseudoConsole(self.0, size) })
    }
}
impl Drop for Console {
    fn drop(&mut self) {
        // SAFETY: exactly one close for this successfully created console.
        unsafe { ClosePseudoConsole(self.0) };
    }
}

fn device(name: &str) -> io::Result<File> {
    let name = wide(name)?;
    // SAFETY: the two callers pass constant NUL-terminated console device names.
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        )
    };
    Ok(File::from(owned(handle)?))
}

/// Open the attached console explicitly, preserving stdin and stdout for control.
pub fn terminal_io() -> io::Result<(File, File)> {
    let input = device("CONIN$")?;
    let output = device("CONOUT$")?;
    // SAFETY: both files are owned by this dedicated console process. The CLI
    // performs editing and Ctrl+C itself and consumes UTF-8 terminal bytes.
    unsafe {
        checked(SetConsoleMode(
            input.as_raw_handle(),
            ENABLE_VIRTUAL_TERMINAL_INPUT,
        ))?;
        checked(SetConsoleMode(
            output.as_raw_handle(),
            ENABLE_PROCESSED_OUTPUT
                | ENABLE_WRAP_AT_EOL_OUTPUT
                | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        ))?;
        checked(SetConsoleCP(65001))?;
        checked(SetConsoleOutputCP(65001))?;
    }
    Ok((input, output))
}

pub fn screen_size(output: &File) -> io::Result<(u16, u16)> {
    let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
    // SAFETY: the output handle remains live and the typed buffer is writable.
    checked(unsafe { GetConsoleScreenBufferInfo(output.as_raw_handle(), &mut info) })?;
    Ok((info.dwSize.X as u16, info.dwSize.Y as u16))
}
