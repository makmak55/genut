//! Externe Prozesse starten, mit Timeout und eingesammelter Ausgabe.

use std::io::{Read, Write};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct Ausgabe {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Ausgabe {
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

/// Führt `cmd` aus, schreibt optional `stdin` und bricht nach `timeout` ab.
pub fn ausfuehren(
    cmd: &mut Command,
    stdin: Option<Vec<u8>>,
    timeout: Duration,
) -> std::io::Result<Ausgabe> {
    cmd.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    if let Some(daten) = stdin {
        if let Some(mut handle) = child.stdin.take() {
            std::thread::spawn(move || {
                let _ = handle.write_all(&daten);
            });
        }
    } else {
        child.stdin.take();
    }
    let mut stdout = child.stdout.take().expect("stdout");
    let mut stderr = child.stderr.take().expect("stderr");
    let aus_thread = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = stdout.read_to_end(&mut v);
        v
    });
    let err_thread = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = stderr.read_to_end(&mut v);
        v
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            let _ = aus_thread.join();
            let _ = err_thread.join();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "Zeitüberschreitung",
            ));
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let stdout = aus_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();
    Ok(Ausgabe {
        status,
        stdout,
        stderr,
    })
}
