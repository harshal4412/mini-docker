use crate::cgroup;
use crate::cli::RunConfig;
use crate::overlay;
use nix::mount::{mount, MsFlags};
use nix::sched::{unshare, CloneFlags};
use nix::unistd::{chroot, sethostname};
use std::env;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

pub fn run_parent(cfg: &RunConfig) {
    unshare(CloneFlags::CLONE_NEWPID | CloneFlags::CLONE_NEWUTS | CloneFlags::CLONE_NEWNS)
        .expect("Failed to unshare namespaces");

    overlay::setup_overlay().expect("Failed to mount overlayfs");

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
    cgroup::setup_cgroup(child_pid, cfg.memory_max, cfg.pids_max)
        .expect("Failed to configure cgroup v2");

    let status = child.wait().expect("Failed to wait on child");
    cgroup::cleanup_cgroup();
    std::process::exit(status.code().unwrap_or(1));
}

pub fn run_child(command_args: &[String]) {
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