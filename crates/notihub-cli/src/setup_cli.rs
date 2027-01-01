//! notihub-setup argument handling, interactive confirmation and output.

use std::io::{BufRead, Write};

use notihub_core::i18n::{lookupf, Lang};
use notihub_core::setup::{
    self, Message, SetupEnv, SetupFs, SetupOptions, SetupReport, SetupRunner, StepStatus,
};

use crate::help;

/// Prompt printed before reading a yes/no answer from the user.
fn prompt_line(lang: Lang, question: &Message) -> String {
    format!("    {} [Y/n] ", question.render(lang))
}

fn answer_is_yes(line: &str) -> bool {
    let answer = line.trim();
    answer.is_empty()
        || answer.eq_ignore_ascii_case("y")
        || answer.eq_ignore_ascii_case("yes")
        || answer == "是"
}

fn render_report(report: &SetupReport, lang: Lang, title: &str, out: &mut dyn Write) {
    for note in &report.notes {
        let _ = writeln!(out, "  {}", note.render(lang));
    }
    for step in &report.steps {
        let message = step.message.render(lang);
        match &step.status {
            StepStatus::Info => {
                let is_heading = message == title
                    || message
                        .chars()
                        .next()
                        .map(|c| c.is_ascii_digit())
                        .unwrap_or(false)
                        && message.contains(". ");
                if message == title {
                    continue;
                }
                if is_heading {
                    let _ = writeln!(out, "\n{message}");
                } else {
                    let _ = writeln!(out, "  - {message}");
                }
            }
            StepStatus::Changed => {
                let _ = writeln!(out, "  ✓ {message}");
            }
            StepStatus::AlreadyDone => {
                let _ = writeln!(out, "  ✓ {message}");
            }
            StepStatus::Declined | StepStatus::Skipped => {
                let _ = writeln!(out, "  - {message}");
            }
            StepStatus::Failed(_) => {
                let _ = writeln!(out, "  ! {message}");
            }
        }
    }
}

/// Run a notihub-setup invocation with injected environment, filesystem,
/// command runner and standard streams. Returns the process exit code.
///
/// Parsing of `--yes` / `--undo` and every confirmation decision is delegated
/// to `notihub_core::setup`; this function only handles `--help` / `--version`,
/// renders localized prompts and prints the report.
pub fn run_setup_cli(
    args: &[String],
    lang: Lang,
    env: &SetupEnv,
    fs: &dyn SetupFs,
    runner: &dyn SetupRunner,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        let _ = write!(out, "{}", help::setup_help_text(lang));
        return 0;
    }
    if args.iter().any(|a| a == "--version") {
        let _ = writeln!(out, "{}", help::VERSION);
        return 0;
    }
    let options = match SetupOptions::parse_args(args.iter().map(String::as_str)) {
        Ok(options) => options,
        Err(message) => {
            let _ = writeln!(err, "{}", message.render(lang));
            let _ = writeln!(err, "{}", lookupf(lang, "Usage: notihub-setup [--yes] [--undo]", &[]));
            return 2;
        }
    };
    let title = lookupf(
        lang,
        if options.undo { "Undoing notiHub setup" } else { "notiHub setup" },
        &[],
    );
    let _ = writeln!(out, "{title}");
    let _ = writeln!(out);
    let _ = out.flush();

    let mut confirm = |question: &Message| -> bool {
        let _ = write!(out, "{}", prompt_line(lang, question));
        let _ = out.flush();
        let mut line = String::new();
        match input.read_line(&mut line) {
            Ok(0) | Err(_) => false,
            Ok(_) => answer_is_yes(&line),
        }
    };
    let report = setup::run(env, fs, runner, options, &mut confirm);
    render_report(&report, lang, &title, out);
    if let Some(aborted) = &report.aborted {
        let _ = writeln!(err, "! {}", aborted.render(lang));
        let _ = writeln!(out);
        return 1;
    }
    let failed = report.failed_count();
    if failed > 0 {
        let _ = writeln!(err, "{}", lookupf(lang, "Command failed", &[]));
        let _ = writeln!(out);
        return 1;
    }
    let _ = writeln!(out, "\n{}", lookupf(lang, "Done", &[]));
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use notihub_core::setup::CmdOutput;
    use std::cell::RefCell;
    use std::collections::{BTreeMap, BTreeSet};
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;

    #[derive(Default)]
    struct MemFs {
        files: Rc<RefCell<BTreeMap<PathBuf, Vec<u8>>>>,
        writes: Rc<RefCell<usize>>,
    }

    impl SetupFs for MemFs {
        fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
            self.files
                .borrow()
                .get(path)
                .cloned()
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no such file"))
        }
        fn write(&self, path: &Path, data: &[u8]) -> std::io::Result<()> {
            *self.writes.borrow_mut() += 1;
            self.files.borrow_mut().insert(path.to_path_buf(), data.to_vec());
            Ok(())
        }
        fn write_atomic(&self, path: &Path, data: &[u8]) -> std::io::Result<()> {
            self.write(path, data)
        }
        fn remove_file(&self, path: &Path) -> std::io::Result<()> {
            self.files.borrow_mut().remove(path);
            Ok(())
        }
        fn exists(&self, path: &Path) -> bool {
            self.files.borrow().contains_key(path)
        }
        fn create_dir_all(&self, _path: &Path) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeRunner {
        have: BTreeSet<String>,
        calls: Rc<RefCell<Vec<String>>>,
    }

    impl SetupRunner for FakeRunner {
        fn have(&self, program: &str) -> bool {
            self.have.contains(program)
        }
        fn run(&self, program: &str, args: &[&str]) -> std::io::Result<CmdOutput> {
            let full = format!("{program} {}", args.join(" "));
            self.calls.borrow_mut().push(full.clone());
            let out = if program == "systemctl" {
                if args.contains(&"is-enabled") {
                    CmdOutput::new(Some(0), "disabled\n", "")
                } else {
                    CmdOutput::new(Some(0), "", "")
                }
            } else {
                CmdOutput::new(Some(0), "", "")
            };
            Ok(out)
        }
    }

    struct Env {
        setup: SetupEnv,
        fs: MemFs,
        runner: FakeRunner,
    }

    fn harness(session: &str, desktop: &str) -> Env {
        let root = PathBuf::from("/tmp/notihub-setup-test");
        let config = root.join("config");
        let data = root.join("data");
        let setup = SetupEnv {
            config_dir: config.clone(),
            data_dir: data.clone(),
            data_search_dirs: vec![data.clone()],
            desktop: desktop.to_string(),
            session: session.to_string(),
            system_portal_dir: root.join("system-portal"),
            system_autostart_dir: root.join("system-autostart"),
        };
        let mut runner = FakeRunner::default();
        runner.have.insert("systemctl".to_string());
        let fs = MemFs::default();
        fs.files.borrow_mut().insert(
            data.join("xdg-desktop-portal")
                .join("portals")
                .join("notihub.portal"),
            b"[Portal]\nName=notiHub\n".to_vec(),
        );
        Env { setup, fs, runner }
    }

    fn run(
        env: &Env,
        lang: Lang,
        args: &[&str],
        input: &str,
    ) -> (i32, String, String) {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let mut reader = Cursor::new(input.as_bytes().to_vec());
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_setup_cli(
            &args,
            lang,
            &env.setup,
            &env.fs,
            &env.runner,
            &mut reader,
            &mut out,
            &mut err,
        );
        (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    #[test]
    fn help_and_version_are_bilingual_and_write_nothing() {
        let env = harness("wayland", "sway");
        for arg in ["--help", "-h"] {
            let (code, out, err) = run(&env, Lang::En, &[arg], "");
            assert_eq!(code, 0);
            assert!(out.contains("Usage: notihub-setup [--yes] [--undo]"));
            assert!(out.contains("Accept every setup step without asking"));
            assert!(err.is_empty());
        }
        let (code, out, _) = run(&env, Lang::ZhCn, &["--help"], "");
        assert_eq!(code, 0);
        assert!(out.contains("用法：notihub-setup [--yes] [--undo]"));
        assert!(out.contains("不询问，接受所有设置步骤"));
        assert!(out.contains("撤销 notihub-setup 所做的更改"));

        for lang in [Lang::En, Lang::ZhCn] {
            let (code, out, _) = run(&env, lang, &["--version"], "");
            assert_eq!(code, 0);
            assert_eq!(out, format!("{}\n", help::VERSION));
        }
        assert_eq!(*env.fs.writes.borrow(), 0);
        assert!(env.runner.calls.borrow().is_empty());
    }

    #[test]
    fn unknown_option_is_localized_and_exits_2() {
        let env = harness("wayland", "sway");
        let (code, out, err) = run(&env, Lang::En, &["--bogus"], "");
        assert_eq!(code, 2);
        assert!(out.is_empty());
        assert!(err.contains("Unknown option: --bogus"));
        assert!(err.contains("Usage: notihub-setup [--yes] [--undo]"));
        let (code, _, err) = run(&env, Lang::ZhCn, &["--bogus"], "");
        assert_eq!(code, 2);
        assert!(err.contains("未知选项：--bogus"));
        assert!(err.contains("用法：notihub-setup [--yes] [--undo]"));
        assert_eq!(*env.fs.writes.borrow(), 0);
        assert!(env.runner.calls.borrow().is_empty());
    }

    #[test]
    fn x11_aborts_without_writing() {
        let env = harness("x11", "sway");
        let (code, out, err) = run(&env, Lang::En, &["--yes"], "");
        assert_eq!(code, 1);
        assert!(out.contains("notiHub setup"));
        assert!(err.contains("This is not a Wayland session."));
        assert_eq!(*env.fs.writes.borrow(), 0);
        assert!(env.runner.calls.borrow().is_empty());

        let (code, out, err) = run(&env, Lang::ZhCn, &["--yes"], "");
        assert_eq!(code, 1);
        assert!(out.contains("notiHub 首次设置"));
        assert!(err.contains("当前不是 Wayland 会话"));
    }

    #[test]
    fn yes_enables_service_and_undo_restores_it_in_temporary_fs() {
        let env = harness("wayland", "sway");
        let (code, out, err) = run(&env, Lang::En, &["--yes"], "");
        assert_eq!(code, 0, "out={out} err={err}");
        assert!(out.contains("1. Notification daemon"));
        assert!(out.contains("✓ notihub.service enabled and started"), "{out}");
        assert!(out.contains("Done"));
        assert!(err.is_empty());
        let calls = env.runner.calls.borrow().clone();
        assert!(calls.iter().any(|c| c == "systemctl --user enable --now notihub.service"), "{calls:?}");
        let state = env.setup.state_file();
        assert!(env.fs.exists(&state));
        // The state file lives only in the in-memory filesystem.
        assert!(!state.exists());

        let (code, out, err) = run(&env, Lang::En, &["--undo", "--yes"], "");
        assert_eq!(code, 0, "out={out} err={err}");
        assert!(out.contains("Undoing notiHub setup"));
        assert!(out.contains("notihub.service disabled and stopped"), "{out}");
        assert!(out.contains("Done"));
        assert!(err.is_empty());
        let calls = env.runner.calls.borrow().clone();
        assert!(calls.iter().any(|c| c == "systemctl --user disable --now notihub.service"), "{calls:?}");
    }

    #[test]
    fn interactive_decline_leaves_service_disabled_and_is_chinese() {
        let env = harness("wayland", "sway");
        let (code, out, err) = run(&env, Lang::ZhCn, &[], "n\nn\n");
        assert_eq!(code, 0, "out={out} err={err}");
        assert!(out.contains("notiHub 首次设置"));
        assert!(out.contains("5. 启动 notiHub"));
        assert!(out.contains("现在启用并启动 notihub.service？ [Y/n]"), "{out}");
        assert!(out.contains("保留 notihub.service 未启用"), "{out}");
        assert!(err.is_empty());
        let calls = env.runner.calls.borrow().clone();
        assert!(!calls.iter().any(|c| c.contains("enable --now")), "{calls:?}");
        // A declined step records no change, so there is nothing to undo.
        let (code, out, _) = run(&env, Lang::ZhCn, &["--undo", "--yes"], "");
        assert_eq!(code, 0);
        assert!(out.contains("没有可撤销的内容"), "{out}");
    }

    #[test]
    fn interactive_accept_enables_service() {
        let env = harness("wayland", "sway");
        let (code, out, err) = run(&env, Lang::En, &[], "y\ny\n");
        assert_eq!(code, 0, "out={out} err={err}");
        assert!(out.contains("Enable and start notihub.service now? [Y/n]"), "{out}");
        assert!(out.contains("✓ notihub.service enabled and started"), "{out}");
        let calls = env.runner.calls.borrow().clone();
        assert!(calls.iter().any(|c| c == "systemctl --user enable --now notihub.service"), "{calls:?}");
    }

    #[test]
    fn eof_declines_safely() {
        assert!(!answer_is_yes("n"));
        assert!(!answer_is_yes("no"));
        assert!(answer_is_yes(""));
        assert!(answer_is_yes("Y"));
        assert!(answer_is_yes("yes"));
        assert!(answer_is_yes(" 是 "));
    }
}
