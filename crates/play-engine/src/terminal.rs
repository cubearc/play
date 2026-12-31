//! Native contextual CLI process and PTY ownership.
use crate::Result;
use crate::workspace::{Context, RunRequest};
use serde::Deserialize;
use serde_json::Value;
use std::path::Path;
use uuid::Uuid;

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[path = "terminal/unix.rs"]
mod platform;
#[cfg(windows)]
#[path = "terminal/windows.rs"]
mod platform;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
mod session;

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    Open {
        context: Context,
        #[serde(deserialize_with = "Option::deserialize")]
        selection: Option<RunRequest>,
        columns: u16,
        rows: u16,
    },
    Read {
        context: Context,
        session_id: Uuid,
    },
    Write {
        context: Context,
        session_id: Uuid,
        input: String,
    },
    Resize {
        context: Context,
        session_id: Uuid,
        columns: u16,
        rows: u16,
    },
    Close {
        context: Context,
        session_id: Uuid,
    },
}

#[derive(Default)]
pub struct Manager {
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    session: Option<session::Session>,
}
impl Manager {
    pub fn handle(
        &mut self,
        command: Command,
        executable: Option<&Path>,
        store: &mut crate::workspace::Manager,
    ) -> Result<Value> {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            if let Command::Open {
                context,
                selection,
                columns,
                rows,
            } = command
            {
                store.authorize_context(&context)?;
                if self.session.as_ref().is_some_and(session::Session::is_open) {
                    return Err("terminal_busy");
                }
                let session = session::Session::open(
                    executable.ok_or("native_policy_unavailable")?,
                    context,
                    selection,
                    columns,
                    rows,
                )?;
                self.session = Some(session);
            } else {
                let session = self.session.as_mut().ok_or("terminal_closed")?;
                session.handle(command, store)?;
            }
            self.session.as_mut().ok_or("terminal_closed")?.view()
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            let _ = (command, executable, store);
            Err("native_policy_unavailable")
        }
    }
    pub fn poll(&mut self) -> Result<Option<crate::protocol::Command>> {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            if let Some(session) = &mut self.session {
                return session.poll();
            }
        }
        Ok(None)
    }
    pub fn reply(&mut self, response: Value) -> Result<()> {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            if let Some(session) = &mut self.session {
                return session.reply(response);
            }
        }
        let _ = response;
        Err("terminal_closed")
    }
    pub fn close(&mut self) {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            self.session.take();
        }
    }
}

pub fn worker() -> Result<()> {
    #[cfg(windows)]
    return platform::worker();
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::process::CommandExt;
        crate::native::restrict()?;
        let executable = std::env::current_exe().map_err(|_| "terminal_unavailable")?;
        let cli = executable
            .parent()
            .ok_or("terminal_unavailable")?
            .join("cube");
        let mut command = std::process::Command::new(cli);
        crate::native::worker_environment(&mut command);
        let _ = command.args(["play", "session"]).exec();
        Err("terminal_unavailable")
    }
    #[cfg(target_os = "linux")]
    {
        // Run the canonical Cube CLI adapter after isolation, without granting
        // filesystem access to exec a second image or load its libraries.
        crate::native::restrict_terminal()?;
        cube_cli::play::run_session_with_policy(|| {
            crate::native::seal_threads().map_err(|code| {
                cube_core::errors::OperationError::new(cube_core::errors::ErrorCode::Io, code)
            })
        })
        .map_err(|_| "terminal_failed")
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    Err("native_policy_unavailable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn opening_requires_an_explicit_selection_and_refuses_authority_fields() {
        let context = json!({"workspace_id":Uuid::new_v4(),"exploration_id":Uuid::new_v4(),"stage_id":Uuid::new_v4()});
        let mut open = json!({"kind":"open","context":context,"columns":80,"rows":24});
        assert!(serde_json::from_value::<Command>(open.clone()).is_err());
        open["selection"] = Value::Null;
        assert!(serde_json::from_value::<Command>(open.clone()).is_ok());
        open["executable"] = json!("/bin/sh");
        assert!(serde_json::from_value::<Command>(open).is_err());
    }
}
