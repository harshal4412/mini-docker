use crate::cgroup;
use crate::cli::RunConfig;
use crate::net;
use crate::overlay;
use nix::fcntl::{fcntl, FcntlArg, FdFlag};
use nix::mount::{mount, MsFlags};
use nix::sched::{unshare, CloneFlags};
use nix::unistd::{chroot, pipe, read, sethostname, write};
use std::env;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

pub fn run_parent(cfg: &RunConfig) {
    let exe = env::current_exe().expect("Failed to get current executable path");

    unshare(CloneFlags::CLONE_NEWPID | CloneFlags::CLONE_NEWUTS | CloneFlags::CLONE_NEWNS)
        .expect("Failed to unshare namespaces");

    overlay::setup_overlay().expect("Failed to mount overlayfs");

    let (ns_ready_r, ns_ready_w) = pipe().expect("Failed to create ready pipe");
    let (veth_done_r, veth_done_w) = pipe().expect("Failed to create done pipe");

    let ready_w_raw: RawFd = ns_ready_w.as_raw_fd();
    let done_r_raw: RawFd = veth_done_r.as_raw_fd();

    let mut cmd = Command::new(exe);
    cmd.arg("child")
        .args(cfg.command_args)
        .env("MINI_DOCKER_READY_FD", ready_w_raw.to_string())
        .env("MINI_DOCKER_DONE_FD", done_r_raw.to_string())
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    unsafe {
        cmd.pre_exec(move || {
            let _ = fcntl(ready_w_raw, FcntlArg::F_SETFD(FdFlag::empty()));
            let _ = fcntl(done_r_raw, FcntlArg::F_SETFD(FdFlag::empty()));
            Ok(())
        });
    }

    let mut child = cmd.spawn().expect("Failed to spawn child process");

    drop(ns_ready_w);
    drop(veth_done_r);

    let mut buf = [0u8; 1];
    let _ = read(ns_ready_r.as_raw_fd(), &mut buf);
    drop(ns_ready_r);

    let child_pid = child.id();
    net::setup_host_veth(child_pid).expect("Failed to configure host veth");
    cgroup::setup_cgroup(child_pid, cfg.memory_max, cfg.pids_max)
        .expect("Failed to configure cgroup v2");

    let _ = write(&veth_done_w, b"1");
    drop(veth_done_w);

    let status = child.wait().expect("Failed to wait on child");
    cgroup::cleanup_cgroup();
    net::cleanup_host_veth();
    std::process::exit(status.code().unwrap_or(1));
}

pub fn run_child(command_args: &[String]) {
    let ready_raw: RawFd = env::var("MINI_DOCKER_READY_FD")
        .expect("Missing MINI_DOCKER_READY_FD")
        .parse()
        .expect("Invalid MINI_DOCKER_READY_FD");
    let done_raw: RawFd = env::var("MINI_DOCKER_DONE_FD")
        .expect("Missing MINI_DOCKER_DONE_FD")
        .parse()
        .expect("Invalid MINI_DOCKER_DONE_FD");

    unsafe {
        env::remove_var("MINI_DOCKER_READY_FD");
        env::remove_var("MINI_DOCKER_DONE_FD");
    }

    let ready_fd: OwnedFd = unsafe { OwnedFd::from_raw_fd(ready_raw) };
    let done_fd: OwnedFd = unsafe { OwnedFd::from_raw_fd(done_raw) };

    sethostname("mini-container").expect("Failed to set hostname");

    unshare(CloneFlags::CLONE_NEWNET).expect("Failed to unshare network namespace");
    net::setup_loopback().expect("Failed to bring up loopback");

    let _ = write(&ready_fd, b"1");
    drop(ready_fd);

    let mut buf = [0u8; 1];
    let _ = read(done_fd.as_raw_fd(), &mut buf);
    drop(done_fd);

    net::setup_container_veth().expect("Failed to configure container veth");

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