use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

use super::Job;

/// Never surface stderr: Git, LFS and gh can include credentials or signed URLs.
/// Drain pipes while polling, including for long transfers and large ref lists.
pub(super) fn run(
    mut cmd: Command,
    job: &Job<'_>,
    input: Option<Vec<u8>>,
    timeout: Duration,
    label: &str,
) -> Result<Zeroizing<Vec<u8>>, String> {
    job.check()?;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .spawn()
        .map_err(|_| format!("{label}，无法启动进程"))?;
    drop(cmd);
    let writer = input.map(|data| {
        let mut stdin = child.stdin.take().expect("piped input");
        thread::spawn(move || stdin.write_all(&data))
    });
    let stdout = child.stdout.take().expect("piped output");
    const LIMIT: u64 = 16 * 1024 * 1024;
    let reader = thread::spawn(move || {
        let mut output = Zeroizing::new(Vec::new());
        stdout.take(LIMIT + 1).read_to_end(&mut output)?;
        Ok::<_, std::io::Error>(output)
    });
    let start = Instant::now();
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                break if status.success() {
                    Ok(())
                } else {
                    Err(label.to_owned())
                };
            }
            Ok(None) if job.check().is_ok() && start.elapsed() < timeout => {
                thread::sleep(Duration::from_millis(30));
            }
            _ => {
                #[cfg(unix)]
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                #[cfg(windows)]
                let _ = crate::tools::command("taskkill.exe")
                    .args(["/PID", &child.id().to_string(), "/T", "/F"])
                    .output();
                let _ = child.kill();
                let _ = child.wait();
                break Err(job
                    .check()
                    .err()
                    .unwrap_or_else(|| format!("{label}，操作超时")));
            }
        }
    };
    result?;
    if let Some(writer) = writer {
        writer.join().map_err(|_| label)?.map_err(|_| label)?;
    }
    let output = reader.join().map_err(|_| label)?.map_err(|_| label)?;
    if output.len() > LIMIT as usize {
        return Err("返回的引用列表过大".into());
    }
    Ok(output)
}
