use std::io::{self, Write};

use notihub_cli::lang::resolve_language;
use notihub_cli::setup_cli::run_setup_cli;
use notihub_core::paths::XdgPaths;
use notihub_core::setup::{SetupEnv, SystemFs, SystemRunner};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paths = XdgPaths::from_env();
    let lang = resolve_language(&paths);
    let env = SetupEnv::from_env();
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let stdout = io::stdout();
    let stderr = io::stderr();
    let mut out = stdout.lock();
    let mut err = stderr.lock();
    let code = run_setup_cli(
        &args,
        lang,
        &env,
        &SystemFs,
        &SystemRunner,
        &mut input,
        &mut out,
        &mut err,
    );
    let _ = out.flush();
    let _ = err.flush();
    std::process::exit(code);
}
