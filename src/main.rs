mod cgroup;
mod cli;
mod net;
mod overlay;
mod reaper;
mod runtime;

use std::env;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        cli::print_usage(&args[0]);
        std::process::exit(1);
    }

    match args[1].as_str() {
        "run" => {
            let cfg = cli::parse_run_args(&args[0], &args[2..]);
            runtime::run_parent(&cfg);
        }
        "child" => runtime::run_child(&args[2..]),
        _ => {
            eprintln!("Unknown command: {}", args[1]);
            cli::print_usage(&args[0]);
            std::process::exit(1);
        }
    }
}