//! A Windows decoder can hang inside synchronous COM. A private child can
//! be killed and reaped without abandoning a thread or occupying a scan slot.
use super::{
    IMAGE_SCAN_TIMEOUT, ImageSignals, MAX_IMAGE_BYTES, OCR_TEXT_LIMIT, inspect_image_windows,
    supported_image_signature,
};
use anyhow::{Context, Result, bail};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const ARG: &str = "--relay-image-worker";
// JSON can escape a character in six bytes. The other fields are small integers and flags.
const MAX_REPLY: usize = OCR_TEXT_LIMIT * 6 + 1024;

pub(crate) fn requested() -> bool {
    std::env::args_os().skip(1).eq([std::ffi::OsStr::new(ARG)])
}

pub(crate) fn run() -> Result<()> {
    std::thread::spawn(|| {
        std::thread::sleep(IMAGE_SCAN_TIMEOUT + Duration::from_secs(2));
        std::process::exit(2);
    });
    let mut input = std::io::stdin().lock();
    let mut flag = [0u8; 1];
    input.read_exact(&mut flag)?;
    let mut bytes = Vec::new();
    input
        .take(MAX_IMAGE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_IMAGE_BYTES || flag[0] > 1 || !supported_image_signature(&bytes) {
        bail!("invalid scan input");
    }
    let signals = inspect_image_windows(&bytes, flag[0] == 1)?;
    // The Rust test runner owns stdout when the worker is hosted by its binary.
    #[cfg(test)]
    let channel = std::io::stderr();
    #[cfg(not(test))]
    let channel = std::io::stdout();
    serde_json::to_writer(channel.lock(), &signals)?;
    Ok(())
}

pub(super) fn inspect(bytes: &[u8], ocr: bool) -> Result<ImageSignals> {
    let mut cmd = Command::new(std::env::current_exe()?);
    #[cfg(not(test))]
    cmd.arg(ARG);
    #[cfg(test)]
    cmd.args([
        "--exact",
        "privacy::image_worker::tests::worker_entry",
        "--nocapture",
    ])
    .env("RELAY_UNIT_IMAGE_WORKER", "decode");
    run_child(cmd, bytes, ocr, IMAGE_SCAN_TIMEOUT)
}

fn run_child(mut cmd: Command, bytes: &[u8], ocr: bool, limit: Duration) -> Result<ImageSignals> {
    let deadline = Instant::now() + limit;
    crate::hidden_process::hide_window_low_priority(&mut cmd);
    cmd.stdin(Stdio::piped());
    #[cfg(test)]
    cmd.stdout(Stdio::null()).stderr(Stdio::piped());
    #[cfg(not(test))]
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().context("unable to start local image worker")?;
    let mut input = child.stdin.take().context("missing scan input pipe")?;
    #[cfg(test)]
    let reply = child.stderr.take().context("missing scan result pipe")?;
    #[cfg(not(test))]
    let reply = child.stdout.take().context("missing scan result pipe")?;
    std::thread::scope(|scope| {
        let writer = scope.spawn(move || {
            input.write_all(&[u8::from(ocr)])?;
            input.write_all(bytes)
        });
        let reader = scope.spawn(move || {
            let mut data = Vec::new();
            reply.take(MAX_REPLY as u64 + 1).read_to_end(&mut data)?;
            Ok::<_, std::io::Error>(data)
        });
        crate::hidden_process::wait_until(&mut child, deadline)?;
        if !child.wait()?.success() {
            bail!("local image worker failed");
        }
        writer
            .join()
            .map_err(|_| anyhow::anyhow!("scan input pipe failed"))??;
        let data = reader
            .join()
            .map_err(|_| anyhow::anyhow!("scan result pipe failed"))??;
        if data.len() > MAX_REPLY {
            bail!("oversized local image scan result");
        }
        serde_json::from_slice(&data).context("invalid local image scan result")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn worker_entry() {
        match std::env::var("RELAY_UNIT_IMAGE_WORKER").as_deref() {
            Ok("decode") => run().unwrap(),
            Ok("stall") => std::thread::park(),
            _ => {}
        }
    }

    #[test]
    fn stalled_decoder_is_reaped_and_another_image_can_be_scanned() {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args([
            "--exact",
            "privacy::image_worker::tests::worker_entry",
            "--nocapture",
        ])
        .env("RELAY_UNIT_IMAGE_WORKER", "stall");
        assert!(run_child(cmd, &[], false, Duration::from_millis(100)).is_err());
        let next = inspect(super::super::tests::ONE_PIXEL_PNG, false).unwrap();
        assert!(next.dimensions_valid);
    }
}
