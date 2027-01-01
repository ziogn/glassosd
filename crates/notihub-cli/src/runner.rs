//! Injectable process execution for the CLI.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Captured output of a short-lived command.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CmdResult {
    pub status: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl CmdResult {
    pub fn success(&self) -> bool {
        self.status == Some(0)
    }
}

/// External commands used by `notihubctl`. Tests substitute a fake.
pub trait CommandRunner {
    /// Whether `program` resolves to an executable file.
    fn have(&self, program: &str) -> bool;
    /// Run a command and capture its output.
    fn run(&self, program: &str, args: &[&str]) -> io::Result<CmdResult>;
    /// Run a command attached to the current terminal and wait for it.
    fn spawn_interactive(&self, program: &str, args: &[&OsStr]) -> io::Result<i32>;
}

/// Real process runner using `PATH` and inherited standard streams.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemRunner;

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

pub fn find_in_path(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let path = PathBuf::from(program);
        return if is_executable(&path) { Some(path) } else { None };
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(program);
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

impl CommandRunner for SystemRunner {
    fn have(&self, program: &str) -> bool {
        find_in_path(program).is_some()
    }

    fn run(&self, program: &str, args: &[&str]) -> io::Result<CmdResult> {
        let output = Command::new(program).args(args).output()?;
        Ok(CmdResult {
            status: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }

    fn spawn_interactive(&self, program: &str, args: &[&OsStr]) -> io::Result<i32> {
        let status = Command::new(program).args(args).status()?;
        Ok(status.code().unwrap_or(1))
    }
}
