//! Running programs, and which system we are on.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, thread};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Os {
    Linux,
    Mac,
    Windows,
}

/// The system we run on. Debug builds can pose as another one, so that every system's
/// commands are tested everywhere.
pub fn os() -> Os {
    if cfg!(debug_assertions) {
        match env::var("TRM_OS").as_deref() {
            Ok("linux") => return Os::Linux,
            Ok("macos") => return Os::Mac,
            Ok("windows") => return Os::Windows,
            _ => {}
        }
    }
    if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::Mac
    } else {
        Os::Linux
    }
}

/// System directories only, so a `curl` planted on the user's PATH is never run.
pub fn system_path() -> std::ffi::OsString {
    env::var_os("TRM_PATH").unwrap_or_else(|| {
        if cfg!(windows) {
            let root = env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
            Path::new(&root).join("System32").into()
        } else {
            "/usr/bin:/bin:/usr/sbin:/sbin:/usr/local/bin".into()
        }
    })
}

/// Run a command, killed after `limit`. Returns the exit code, stdout and stderr.
pub fn run(mut cmd: Command, limit: Duration) -> Option<(i32, String, String)> {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // no console window
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    // drain both pipes while waiting, a large page must not block the child
    let drain = |mut pipe: Box<dyn Read + Send>| {
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.read_to_end(&mut buf);
            String::from_utf8_lossy(&buf).into_owned()
        })
    };
    let out = drain(Box::new(child.stdout.take()?));
    let err = drain(Box::new(child.stderr.take()?));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().ok()? {
            break status;
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            break child.wait().ok()?;
        }
        thread::sleep(Duration::from_millis(50));
    };
    Some((
        status.code().unwrap_or(-1),
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    ))
}

/// Run a system tool. Returns its exit code (-1 if it cannot run) and all it printed.
pub fn run_tool(name: &str, args: &[&str], limit: Duration) -> (i32, String) {
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    let found: PathBuf = env::split_paths(&system_path())
        .map(|d| d.join(&file))
        .find(|p| p.is_file())
        .unwrap_or_else(|| name.into());
    let mut c = Command::new(found);
    c.args(args).env("PATH", system_path());
    run(c, limit).map_or((-1, String::new()), |r| (r.0, r.1 + &r.2))
}
