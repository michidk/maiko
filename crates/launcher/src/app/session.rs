use crate::{
    report,
    settings::{self, Settings},
};
use std::{path::Path, process::Child};
pub(super) struct Session(Child);

impl Session {
    pub(super) fn launch(program: &Path, game: &Path, settings: &Settings) -> Result<Self, String> {
        let executable = program.join(settings::GAME);
        let mut command = std::process::Command::new(&executable);
        command.args(settings.arguments(game)).current_dir(program);
        if let Some(backend) = settings.renderer_backend() {
            command.env("WGPU_BACKEND", backend);
        }
        // The game is a console program; without the setting it runs without a window for its
        // log (the log file is written either way).
        #[cfg(windows)]
        if !settings.console {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }

        command.spawn().map(Self).map_err(|error| {
            format!(
                "Redguard could not be started from {}:\n{error}",
                executable.display()
            )
        })
    }
    pub(super) fn poll(&mut self) -> Result<Option<End>, String> {
        let Some(status) = self
            .0
            .try_wait()
            .map_err(|error| format!("Lost track of the game: {error}"))?
        else {
            return Ok(None);
        };
        Ok(Some(if status.success() {
            End::Quit
        } else {
            End::Failed(report::Exit {
                pid: self.0.id(),
                status: status.to_string(),
            })
        }))
    }
}
pub(super) enum End {
    Quit,
    Failed(report::Exit),
}
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn distinguishes_normal_exit_from_failure() {
        for code in [0, 7] {
            let mut session = Session(
                std::process::Command::new("sh")
                    .args(["-c", &format!("exit {code}")])
                    .spawn()
                    .unwrap(),
            );
            let pid = session.0.id();
            session.0.wait().unwrap();
            match session.poll().unwrap().unwrap() {
                End::Quit => assert_eq!(code, 0),
                End::Failed(exit) => {
                    assert_eq!(code, 7);
                    assert_eq!(exit.pid, pid);
                }
            }
        }
    }
}
