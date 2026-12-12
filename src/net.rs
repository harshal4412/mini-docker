use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Command, Stdio};
use nix::mount::{umount2, MntFlags};

const SUBNET_CIDR: &str = "10.200.0.0/24";
const NETNS_DIR: &str = "/var/run/netns";
const NETNS_PATH: &str = "/var/run/netns/mini-ctr";

pub fn setup_loopback() -> io::Result<()> {
    run_ip(&["link", "set", "lo", "up"])
}

pub fn setup_host_veth(child_pid: u32) -> io::Result<()> {
    cleanup_host_veth();

    fs::create_dir_all(NETNS_DIR)?;
    let ns_link = Path::new(NETNS_PATH);
    remove_netns_entry(ns_link);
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

    fs::write("/proc/sys/net/ipv4/ip_forward", "1")?;
    ensure_forward_rules()?;
    ensure_nat_rule()?;

    Ok(())
}

pub fn setup_container_veth(ip_addr: &str) -> io::Result<()> {
    let cidr = format!("{}/24", ip_addr);
    run_ip(&["link", "set", "veth-ctr", "name", "eth0"])?;
    run_ip(&["addr", "add", &cidr, "dev", "eth0"])?;
    run_ip(&["link", "set", "eth0", "up"])?;
    run_ip(&["route", "add", "default", "via", "10.200.0.1"])?;

    Ok(())
}

pub fn cleanup_host_veth() {
    remove_nat_rule();
    remove_forward_rules();
    delete_if_exists("veth-host");
    remove_netns_entry(Path::new(NETNS_PATH));
}

fn remove_netns_entry(path: &Path) {
    let _ = umount2(path, MntFlags::MNT_DETACH);
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_dir() {
                let _ = fs::remove_dir_all(path);
            } else {
                let _ = fs::remove_file(path);
            }
        }
        Err(_) => {}
    }
}

fn ensure_forward_rules() -> io::Result<()> {
    let rules: [&[&str]; 2] = [
        &["-C", "FORWARD", "-s", SUBNET_CIDR, "-j", "ACCEPT"],
        &[
            "-C",
            "FORWARD",
            "-d",
            SUBNET_CIDR,
            "-m",
            "conntrack",
            "--ctstate",
            "RELATED,ESTABLISHED",
            "-j",
            "ACCEPT",
        ],
    ];

    for check_args in rules {
        let exists = Command::new("iptables")
            .args(check_args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);

        if !exists {
            let mut add_args: Vec<&str> = check_args.to_vec();
            add_args[0] = "-I";
            run_iptables(&add_args)?;
        }
    }

    Ok(())
}

fn remove_forward_rules() {
    let rules: [&[&str]; 2] = [
        &["-D", "FORWARD", "-s", SUBNET_CIDR, "-j", "ACCEPT"],
        &[
            "-D",
            "FORWARD",
            "-d",
            SUBNET_CIDR,
            "-m",
            "conntrack",
            "--ctstate",
            "RELATED,ESTABLISHED",
            "-j",
            "ACCEPT",
        ],
    ];

    for del_args in rules {
        let _ = Command::new("iptables")
            .args(del_args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn ensure_nat_rule() -> io::Result<()> {
    let exists = Command::new("iptables")
        .args([
            "-t",
            "nat",
            "-C",
            "POSTROUTING",
            "-s",
            SUBNET_CIDR,
            "-j",
            "MASQUERADE",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if !exists {
        run_iptables(&[
            "-t",
            "nat",
            "-A",
            "POSTROUTING",
            "-s",
            SUBNET_CIDR,
            "-j",
            "MASQUERADE",
        ])?;
    }

    Ok(())
}

fn remove_nat_rule() {
    let exists = Command::new("iptables")
        .args([
            "-t",
            "nat",
            "-C",
            "POSTROUTING",
            "-s",
            SUBNET_CIDR,
            "-j",
            "MASQUERADE",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);

    if exists {
        let _ = run_iptables(&[
            "-t",
            "nat",
            "-D",
            "POSTROUTING",
            "-s",
            SUBNET_CIDR,
            "-j",
            "MASQUERADE",
        ]);
    }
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

fn run_iptables(args: &[&str]) -> io::Result<()> {
    let status = Command::new("iptables").args(args).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::Other,
            format!("iptables {:?} exited with {}", args, status),
        ))
    }
}