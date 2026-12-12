mod cgroup;
mod cli;
mod net;
mod overlay;
mod reaper;
mod runtime;

use cli::{parse_args, CliAction};

fn main() {
    match parse_args() {
        Ok(CliAction::Run(cfg)) => runtime::run_parent(&cfg),
        Ok(CliAction::Child(cmd_args)) => runtime::run_child(&cmd_args),
        Err(msg) => {
            eprintln!("{}", msg);
            std::process::exit(1);
        }
    }
}