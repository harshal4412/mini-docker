use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Command, Stdio};

pub fn setup_loopback() -> io::Result<()> {
    run_ip(&["link", "set", "lo", "up"])
}

pub fn setup_host_veth(child_pid: u32) -> io::Result<()> {
    cleanup_host_veth();

    fs::create_dir_all("/var/run/netns")?;
    let ns_link = Path::new("/var/run/netns/mini-ctr");
    let ns_target = format!("/proc/{}/ns/net", child_pid);
    symlink(&ns_target, ns_link)?;

    run_ip(&[
        "link",
        "add",
        "veth-host",
        "type",
        "veth",
        "peer",
        "name",
        "veth-ctr",
    ])?;
    run_ip(&["addr", "add", "10.200.0.1/24", "dev", "veth-host"])?;
    run_ip(&["link", "set", "veth-host", "up"])?;
    run_ip(&["link", "set", "veth-ctr", "netns", "mini-ctr"])?;

    Ok(())
}

pub fn setup_container_veth() -> io::Result<()> {
    run_ip(&["link", "set", "veth-ctr", "name", "eth0"])?;
    run_ip(&["addr", "add", "10.200.0.2/24", "dev", "eth0"])?;
    run_ip(&["link", "set", "eth0", "up"])?;
    run_ip(&["route", "add", "default", "via", "10.200.0.1"])?;

    Ok(())
}

pub fn cleanup_host_veth() {
    delete_if_exists("veth-host");
    let _ = fs::remove_file("/var/run/netns/mini-ctr");
}

fn delete_if_exists(ifname: &str) {
    let exists = Command::new("ip")
        .args(["link", "show", ifname])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if exists {
        let _ = run_ip(&["link", "del", ifname]);
    }
}

fn run_ip(args: &[&str]) -> io::Result<()> {
    let status = Command::new("ip").args(args).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::Other,
            format!("ip {:?} exited with {}", args, status),
        ))
    }
}