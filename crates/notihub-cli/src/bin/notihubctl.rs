use std::io::{self, Write};

use notihub_cli::client::ZbusClient;
use notihub_cli::ctl::{run_ctl, CtlEnv};
use notihub_cli::runner::SystemRunner;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let env = CtlEnv::from_process();
    let runner = SystemRunner;
    let client = ZbusClient::from_env();
    let stdout = io::stdout();
    let stderr = io::stderr();
    let mut out = stdout.lock();
    let mut err = stderr.lock();
    let code = run_ctl(&args, &env, &runner, &client, &mut out, &mut err);
    let _ = out.flush();
    let _ = err.flush();
    std::process::exit(code);
}
