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
