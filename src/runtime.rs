use crate::cgroup;
use crate::cli::RunConfig;
use crate::net;
use crate::overlay;
use crate::reaper;
use nix::mount::{mount, umount2, MntFlags, MsFlags};
use nix::sched::{unshare, CloneFlags};
use nix::sys::stat::{makedev, mknod, Mode, SFlag};
use nix::sys::wait::{waitpid, WaitPidFlag, WaitStatus};
use nix::unistd::{chdir, fork, pipe, pivot_root, read, sethostname, write, ForkResult, Pid};
use std::env;
use std::fs;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

pub fn run_parent(cfg: &RunConfig) {
    let exe = env::current_exe().expect("Failed to get current executable path");

    unshare(CloneFlags::CLONE_NEWPID | CloneFlags::CLONE_NEWUTS | CloneFlags::CLONE_NEWNS)
        .expect("Failed to unshare namespaces");

    mount(
        None::<&str>,
        "/",
        None::<&str>,
        MsFlags::MS_REC | MsFlags::MS_PRIVATE,
        None::<&str>,
    )
    .expect("Failed to make / private");

    overlay::setup_overlay().expect("Failed to mount overlayfs");

    let (ns_ready_r, ns_ready_w) = pipe().expect("Failed to create ready pipe");
    let (veth_done_r, veth_done_w) = pipe().expect("Failed to create done pipe");

    let ready_w_raw: RawFd = ns_ready_w.as_raw_fd();
    let done_r_raw: RawFd = veth_done_r.as_raw_fd();

    let encoded_envs = cfg
        .envs
        .iter()
        .map(|(k, v)| format!("{}={}", k, v))
        .collect::<Vec<_>>()
        .join("\n");

    let mut cmd = Command::new(exe);
    cmd.arg("child")
        .args(&cfg.command_args)
        .env("MINI_DOCKER_READY_FD", ready_w_raw.to_string())
        .env("MINI_DOCKER_DONE_FD", done_r_raw.to_string())
        .env("MINI_DOCKER_HOSTNAME", &cfg.hostname)
        .env("MINI_DOCKER_IP", &cfg.ip)
        .env("MINI_DOCKER_ENVS", encoded_envs)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    if let Some(wd) = &cfg.workdir {
        cmd.env("MINI_DOCKER_WORKDIR", wd);
    }

    unsafe {
        cmd.pre_exec(move || {
            let _ = nix::fcntl::fcntl(
                ready_w_raw,
                nix::fcntl::FcntlArg::F_SETFD(nix::fcntl::FdFlag::empty()),
            );
            let _ = nix::fcntl::fcntl(
                done_r_raw,
                nix::fcntl::FcntlArg::F_SETFD(nix::fcntl::FdFlag::empty()),
            );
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
    cgroup::setup_cgroup(child_pid, cfg.memory_max.as_deref(), cfg.pids_max.as_deref())
        .expect("Failed to configure cgroup v2");

    let _ = write(&veth_done_w, b"1");
    drop(veth_done_w);

    let status = child.wait().expect("Failed to wait on child");
    reaper::reap_children();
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
    let ctr_hostname =
        env::var("MINI_DOCKER_HOSTNAME").unwrap_or_else(|_| "mini-container".to_string());
    let ctr_ip = env::var("MINI_DOCKER_IP").unwrap_or_else(|_| "10.200.0.2".to_string());
    let raw_envs = env::var("MINI_DOCKER_ENVS").unwrap_or_default();
    let ctr_workdir = env::var("MINI_DOCKER_WORKDIR").ok();

    unsafe {
        env::remove_var("MINI_DOCKER_READY_FD");
        env::remove_var("MINI_DOCKER_DONE_FD");
        env::remove_var("MINI_DOCKER_HOSTNAME");
        env::remove_var("MINI_DOCKER_IP");
        env::remove_var("MINI_DOCKER_ENVS");
        env::remove_var("MINI_DOCKER_WORKDIR");
    }

    let ctr_envs: Vec<(String, String)> = raw_envs
        .lines()
        .filter(|line| !line.is_empty())
        .filter_map(|line| line.split_once('=').map(|(k, v)| (k.to_string(), v.to_string())))
        .collect();

    let ready_fd: OwnedFd = unsafe { OwnedFd::from_raw_fd(ready_raw) };
    let done_fd: OwnedFd = unsafe { OwnedFd::from_raw_fd(done_raw) };

    sethostname(&ctr_hostname).expect("Failed to set hostname");

    unshare(CloneFlags::CLONE_NEWNET).expect("Failed to unshare network namespace");
    net::setup_loopback().expect("Failed to bring up loopback");

    let _ = write(&ready_fd, b"1");
    drop(ready_fd);

    let mut buf = [0u8; 1];
    let _ = read(done_fd.as_raw_fd(), &mut buf);
    drop(done_fd);

    net::setup_container_veth(&ctr_ip).expect("Failed to configure container veth");

    unshare(CloneFlags::CLONE_NEWNS).expect("Failed to unshare child mount namespace");
    mount(
        None::<&str>,
        "/",
        None::<&str>,
        MsFlags::MS_REC | MsFlags::MS_PRIVATE,
        None::<&str>,
    )
    .expect("Failed to make child / private");

    setup_pivot_root("./overlay/merged").expect("Failed to pivot_root");

    mount(
        Some("proc"),
        "/proc",
        Some("proc"),
        MsFlags::empty(),
        None::<&str>,
    )
    .expect("Failed to mount /proc");

    mount(
        Some("sysfs"),
        "/sys",
        Some("sysfs"),
        MsFlags::empty(),
        None::<&str>,
    )
    .expect("Failed to mount /sys");

    fs::create_dir_all("/sys/fs/cgroup").expect("Failed to create /sys/fs/cgroup");
    let _ = mount(
        Some("cgroup2"),
        "/sys/fs/cgroup",
        Some("cgroup2"),
        MsFlags::empty(),
        None::<&str>,
    );

    fs::create_dir_all("/dev").expect("Failed to create /dev");
    mount(
        Some("tmpfs"),
        "/dev",
        Some("tmpfs"),
        MsFlags::empty(),
        Some("mode=0755"),
    )
    .expect("Failed to mount /dev");

    setup_dev_nodes();

    let _ = fs::create_dir_all("/etc");
    let _ = fs::write("/etc/resolv.conf", "nameserver 1.1.1.1\nnameserver 8.8.8.8\n");

    if let Some(wd) = ctr_workdir {
        fs::create_dir_all(&wd).expect("Failed to create workdir");
        chdir(wd.as_str()).expect("Failed to chdir to workdir");
    }

    match unsafe { fork() }.expect("Failed to fork container init child") {
        ForkResult::Child => {
            let mut exec_cmd = Command::new(&command_args[0]);
            exec_cmd.args(&command_args[1..]);
            for (k, v) in &ctr_envs {
                exec_cmd.env(k, v);
            }
            let err = exec_cmd.exec();

            eprintln!("Failed to exec {}: {}", command_args[0], err);
            std::process::exit(1);
        }
        ForkResult::Parent { child: init_pid } => {
            let mut exit_code = 1;
            loop {
                match waitpid(Pid::from_raw(-1), Some(WaitPidFlag::empty())) {
                    Ok(WaitStatus::Exited(pid, code)) => {
                        if pid == init_pid {
                            exit_code = code;
                            reaper::reap_children();
                            break;
                        }
                    }
                    Ok(WaitStatus::Signaled(pid, sig, _)) => {
                        if pid == init_pid {
                            exit_code = 128 + (sig as i32);
                            reaper::reap_children();
                            break;
                        }
                    }
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
            std::process::exit(exit_code);
        }
    }
}

fn setup_dev_nodes() {
    let mode = Mode::S_IRUSR
        | Mode::S_IWUSR
        | Mode::S_IRGRP
        | Mode::S_IWGRP
        | Mode::S_IROTH
        | Mode::S_IWOTH;
    let nodes: [(&str, u64, u64); 6] = [
        ("/dev/null", 1, 3),
        ("/dev/zero", 1, 5),
        ("/dev/full", 1, 7),
        ("/dev/random", 1, 8),
        ("/dev/urandom", 1, 9),
        ("/dev/tty", 5, 0),
    ];

    for (path, major, minor) in nodes {
        let _ = mknod(Path::new(path), SFlag::S_IFCHR, mode, makedev(major, minor));
    }
}

fn setup_pivot_root(new_root: &str) -> std::io::Result<()> {
    let root_path = Path::new(new_root);

    mount(
        Some(root_path),
        root_path,
        None::<&str>,
        MsFlags::MS_BIND | MsFlags::MS_REC,
        None::<&str>,
    )
    .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

    let put_old = root_path.join("old_root");
    fs::create_dir_all(&put_old)?;

    pivot_root(root_path, &put_old)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

    chdir("/").map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

    umount2("/old_root", MntFlags::MNT_DETACH)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;

    let _ = fs::remove_dir("/old_root");
    Ok(())
}