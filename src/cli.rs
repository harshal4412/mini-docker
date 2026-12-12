use std::env;

#[derive(Debug, Clone)]
pub struct RunConfig {
    pub hostname: String,
    pub ip: String,
    pub memory_max: Option<String>,
    pub pids_max: Option<String>,
    pub envs: Vec<(String, String)>,
    pub workdir: Option<String>,
    pub command_args: Vec<String>,
}

pub enum CliAction {
    Run(RunConfig),
    Child(Vec<String>),
}

pub fn parse_args() -> Result<CliAction, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        return Err("Usage: mini-docker run [--hostname NAME] [--ip IP] [--memory BYTES] [--pids N] [--env K=V] [--workdir DIR] <cmd> [args...]".to_string());
    }

    match args[0].as_str() {
        "child" => {
            if args.len() < 2 {
                return Err("Missing command for child".to_string());
            }
            Ok(CliAction::Child(args[1..].to_vec()))
        }
        "run" => {
            let mut hostname = "mini-container".to_string();
            let mut ip = "10.200.0.2".to_string();
            let mut memory_max = None;
            let mut pids_max = None;
            let mut envs = Vec::new();
            let mut workdir = None;
            let mut i = 1;

            while i < args.len() {
                match args[i].as_str() {
                    "--hostname" => {
                        i += 1;
                        hostname = args.get(i).ok_or("--hostname requires a value")?.clone();
                    }
                    "--ip" => {
                        i += 1;
                        ip = args.get(i).ok_or("--ip requires a value")?.clone();
                    }
                    "--memory" => {
                        i += 1;
                        memory_max = Some(args.get(i).ok_or("--memory requires a value")?.clone());
                    }
                    "--pids" => {
                        i += 1;
                        pids_max = Some(args.get(i).ok_or("--pids requires a value")?.clone());
                    }
                    "--env" => {
                        i += 1;
                        let kv = args.get(i).ok_or("--env requires KEY=VALUE")?;
                        let (k, v) = kv
                            .split_once('=')
                            .ok_or_else(|| format!("Invalid --env value (expected KEY=VALUE): {}", kv))?;
                        envs.push((k.to_string(), v.to_string()));
                    }
                    "--workdir" => {
                        i += 1;
                        workdir = Some(args.get(i).ok_or("--workdir requires a value")?.clone());
                    }
                    "--" => {
                        i += 1;
                        break;
                    }
                    arg if arg.starts_with('-') => {
                        return Err(format!("Unknown flag: {}", arg));
                    }
                    _ => break,
                }
                i += 1;
            }

            if i >= args.len() {
                return Err("Missing command to run".to_string());
            }

            Ok(CliAction::Run(RunConfig {
                hostname,
                ip,
                memory_max,
                pids_max,
                envs,
                workdir,
                command_args: args[i..].to_vec(),
            }))
        }
        other => Err(format!("Unknown subcommand: {}", other)),
    }
}