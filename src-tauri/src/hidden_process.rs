use std::process::Command;

/// Windows `CREATE_NO_WINDOW`: helper tools (FFmpeg, yt-dlp, reg.exe…) run
/// without flashing a console window.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Windows `BELOW_NORMAL_PRIORITY_CLASS`: a long helper task gives way to the
/// game and OBS while streaming.
#[cfg(windows)]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

pub(crate) fn hide_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// Same as `hide_window`, at a lower priority than the user's programs.
pub(crate) fn hide_window_low_priority(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// Kills and reaps a local helper on timeout or a failed process query.
pub(crate) fn wait_until(
    child: &mut std::process::Child,
    deadline: std::time::Instant,
) -> anyhow::Result<()> {
    use anyhow::Context;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return Ok(()),
            Ok(None) => {}
            // Cannot watch it any more: stop it rather than leave it running.
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error).context("failed to monitor local helper");
            }
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("local helper timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Runs a helper to its end or to the deadline and returns what it wrote on
/// its standard output. The output is read while the helper runs: a full pipe
/// would block it until the deadline. A helper that hangs is killed.
pub(crate) fn output_until(
    mut command: Command,
    deadline: std::time::Instant,
) -> Option<(std::process::ExitStatus, Vec<u8>)> {
    use std::io::Read;
    let mut child = command.stdout(std::process::Stdio::piped()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.read_to_end(&mut bytes);
        bytes
    });
    let ended = wait_until(&mut child, deadline);
    let bytes = reader.join().ok()?;
    ended.ok()?;
    Some((child.wait().ok()?, bytes))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_helper_that_writes_more_than_a_pipe_holds_still_ends() {
        let mut command = Command::new("cmd");
        command.args([
            "/c",
            "for /L %i in (1,1,4000) do @echo 0123456789012345678901234567890123456789",
        ]);
        hide_window(&mut command);
        let deadline = Instant::now() + Duration::from_secs(60);
        let (status, stdout) = output_until(command, deadline).expect("the helper was stopped");
        assert!(status.success());
        assert!(stdout.len() > 160_000, "{}", stdout.len());
    }

    #[test]
    fn a_helper_that_hangs_is_killed_at_the_deadline() {
        let mut command = Command::new("ping");
        command.args(["-n", "60", "127.0.0.1"]);
        hide_window(&mut command);
        let started = Instant::now();
        assert!(output_until(command, started + Duration::from_millis(300)).is_none());
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
