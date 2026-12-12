pub struct RunConfig<'a> {
    pub memory_max: Option<&'a str>,
    pub pids_max: Option<&'a str>,
    pub command_args: &'a [String],
}

pub fn print_usage(prog: &str) {
    eprintln!(
        "Usage: {} run [--memory <bytes>] [--pids <count>] <command> [args...]",
        prog
    );
}

pub fn parse_run_args<'a>(prog: &str, rest: &'a [String]) -> RunConfig<'a> {
    let mut memory_max: Option<&'a str> = None;
    let mut pids_max: Option<&'a str> = None;
    let mut i = 0;

    while i < rest.len() {
        match rest[i].as_str() {
            "--memory" => {
                if i + 1 >= rest.len() {
                    eprintln!("Missing value for --memory");
                    print_usage(prog);
                    std::process::exit(1);
                }
                memory_max = Some(rest[i + 1].as_str());
                i += 2;
            }
            "--pids" => {
                if i + 1 >= rest.len() {
                    eprintln!("Missing value for --pids");
                    print_usage(prog);
                    std::process::exit(1);
                }
                pids_max = Some(rest[i + 1].as_str());
                i += 2;
            }
            _ => break,
        }
    }

    if i >= rest.len() {
        eprintln!("Missing command to run");
        print_usage(prog);
        std::process::exit(1);
    }

    RunConfig {
        memory_max,
        pids_max,
        command_args: &rest[i..],
    }
}