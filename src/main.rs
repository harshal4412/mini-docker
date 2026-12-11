use nix::mount::{mount, MsFlags};
use nix::sched::{unshare, CloneFlags};
use nix::unistd::{chroot, sethostname};
use std::env;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

fn main(){
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: {} run <command> [args...]", args[0]);
        std::process::exit(1);
    }

    match args[1].as_str(){
        "run" => run_parent(&args[2..]),
        "child" => run_child(&args[2..]),
        _ => {
            eprintln!("Unknown command: {}", args[1]);
            std::process::exit(1);
        }
    }
}

fn run_parent(command_args: &[String]) {
    unshare(CloneFlags::CLONE_NEWPID | CloneFlags::CLONE_NEWUTS | CloneFlags::CLONE_NEWNS)
        .expect("Failed to unshare namespaces");

    let exe = env::current_exe().expect("Failed to get current executable path");

    let mut child = Command::new(exe)
        .arg("child")
        .args(command_args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .spawn()
        .expect("Failed to spawn child process");

    let status = child.wait().expect("Failed to wait on child");
    std::process::exit(status.code().unwrap_or(1));
}

fn run_child(command_args: &[String]) {
    sethostname("mini-container").expect("Failed to set hostname");

    let rootfs = Path::new("./rootfs");
    chroot(rootfs).expect("Failed to chroot");
    env::set_current_dir("/").expect("Failed to change direectory to /");

    mount(
        Some("proc"),
        "/proc",
        Some("proc"),
        MsFlags::empty(),
        None::<&str>,
    )
    .expect("Failed tp mount /proc");

    let err = Command::new(&command_args[0])
        .args(&command_args[1..])
        .exec();

    eprintln!("Failed to exec {}: {}", command_args[0], err);
    std::process::exit(1);
}