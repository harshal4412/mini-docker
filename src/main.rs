use nix::mount::{mount, MsFlags};
use nix::sched::{unshare, CloneFlags};
use nix::unistd::{chroot, sethostname};
use std::env;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

struct RunConfig<'a> {
    memory_max: Option<&'a str>,
    pids_max: Option<&'a str>,
    command_args: &'a [String],
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage(&args[0]);
        std::process::exit(1);
    }

    match args[1].as_str() {
        "run" => {
            let cfg = parse_run_args(&args[0], &args[2..]);
            run_parent(&cfg);
        }
        "child" => run_child(&args[2..]),
        _ => {
            eprintln!("Unknown command: {}", args[1]);
            print_usage(&args[0]);
            std::process::exit(1);
        }
    }
}

fn print_usage(prog: &str) {
    eprintln!(
        "Usage: {} run [--memory <bytes>] [--pids <count>] <command> [args...]",
        prog
    );
}

fn parse_run_args<'a>(prog: &str, rest: &'a [String]) -> RunConfig<'a> {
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

fn setup_overlay() -> std::io::Result<()> {
    fs::create_dir_all("./overlay/upper")?;
    fs::create_dir_all("./overlay/work")?;
    fs::create_dir_all("./overlay/merged")?;

    let opts = "lowerdir=./rootfs,upperdir=./overlay/upper,workdir=./overlay/work";
    mount(
        Some("overlay"),
        "./overlay/merged",
        Some("overlay"),
        MsFlags::empty(),
        Some(opts),
    )
    .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

    Ok(())
}

fn run_parent(cfg: &RunConfig) {
    unshare(CloneFlags::CLONE_NEWPID | CloneFlags::CLONE_NEWUTS | CloneFlags::CLONE_NEWNS)
        .expect("Failed to unshare namespaces");

    setup_overlay().expect("Failed to mount overlayfs");

    let exe = env::current_exe().expect("Failed to get current executable path");

    let mut child = Command::new(exe)
        .arg("child")
        .args(cfg.command_args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("Failed to spawn child process");

    let child_pid = child.id();
    setup_cgroup(child_pid, cfg.memory_max, cfg.pids_max).expect("Failed to configure cgroup v2");

    let status = child.wait().expect("Failed to wait on child");
    let _ = fs::remove_dir("/sys/fs/cgroup/mini-docker");
    std::process::exit(status.code().unwrap_or(1));
}

fn setup_cgroup(pid: u32, memory_max: Option<&str>, pids_max: Option<&str>) -> std::io::Result<()> {
    let cg_dir = Path::new("/sys/fs/cgroup/mini-docker");
    if !cg_dir.exists() {
        fs::create_dir_all(cg_dir)?;
    }

    let root_subtree = Path::new("/sys/fs/cgroup/cgroup.subtree_control");
    let current = fs::read_to_string(root_subtree).unwrap_or_default();
    let mut to_enable = Vec::new();
    if memory_max.is_some() && !current.contains("memory") {
        to_enable.push("+memory");
    }
    if pids_max.is_some() && !current.contains("pids") {
        to_enable.push("+pids");
    }
    if !to_enable.is_empty() {
        fs::write(root_subtree, to_enable.join(" "))?;
    }

    if let Some(mem) = memory_max {
        fs::write(cg_dir.join("memory.max"), mem)?;
    }
    if let Some(pids) = pids_max {
        fs::write(cg_dir.join("pids.max"), pids)?;
    }

    fs::write(cg_dir.join("cgroup.procs"), pid.to_string())?;
    Ok(())
}

fn run_child(command_args: &[String]) {
    sethostname("mini-container").expect("Failed to set hostname");

    let rootfs = Path::new("./overlay/merged");
    chroot(rootfs).expect("Failed to chroot");
    env::set_current_dir("/").expect("Failed to change directory to /");

    mount(
        Some("proc"),
        "/proc",
        Some("proc"),
        MsFlags::empty(),
        None::<&str>,
    )
    .expect("Failed to mount /proc");

    let err = Command::new(&command_args[0])
        .args(&command_args[1..])
        .exec();

    eprintln!("Failed to exec {}: {}", command_args[0], err);
    std::process::exit(1);
}