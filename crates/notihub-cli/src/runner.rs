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

/// Split an EDITOR/VISUAL command string into argv words without invoking a
/// shell. Supports single quotes, double quotes and backslash escapes; no
/// variable expansion, globbing or command operators are interpreted.
pub fn split_command_line(input: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = input.chars();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if q == '"' && c == '\\' {
                    match chars.next() {
                        Some(next @ ('"' | '\\' | '$' | '`')) => current.push(next),
                        Some(next) => {
                            current.push('\\');
                            current.push(next);
                        }
                        None => return Err("unterminated escape in command".to_string()),
                    }
                } else {
                    current.push(c);
                }
            }
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    in_word = true;
                }
                '\\' => match chars.next() {
                    Some(next) => {
                        current.push(next);
                        in_word = true;
                    }
                    None => return Err("trailing backslash in command".to_string()),
                },
                c if c.is_whitespace() => {
                    if in_word {
                        args.push(std::mem::take(&mut current));
                        in_word = false;
                    }
                }
                other => {
                    current.push(other);
                    in_word = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err("unterminated quote in command".to_string());
    }
    if in_word {
        args.push(current);
    }
    Ok(args)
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

#[cfg(test)]
mod tests {
    use super::split_command_line;

    #[test]
    fn splits_editor_commands_without_a_shell() {
        assert_eq!(split_command_line("code --wait").unwrap(), vec!["code", "--wait"]);
        assert_eq!(
            split_command_line("  '/opt/my editor/ed' --flag \"a b\" ").unwrap(),
            vec!["/opt/my editor/ed", "--flag", "a b"]
        );
        assert_eq!(
            split_command_line("sh -c 'echo hi; rm -rf /'").unwrap(),
            vec!["sh", "-c", "echo hi; rm -rf /"]
        );
        assert_eq!(split_command_line("").unwrap(), Vec::<String>::new());
        assert_eq!(split_command_line("ed \"\"").unwrap(), vec!["ed", ""]);
    }

    #[test]
    fn rejects_unterminated_quotes_and_trailing_backslash() {
        assert!(split_command_line("ed 'oops").is_err());
        assert!(split_command_line("ed \"oops").is_err());
        assert!(split_command_line("ed \\").is_err());
    }
}
