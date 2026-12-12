use std::fs;
use std::io;
use std::path::Path;

const CGROUP_DIR: &str = "/sys/fs/cgroup/mini-docker";
const ROOT_SUBTREE_CONTROL: &str = "/sys/fs/cgroup/cgroup.subtree_control";

pub fn setup_cgroup(pid: u32, memory_max: Option<&str>, pids_max: Option<&str>) -> io::Result<()> {
    let cg_dir = Path::new(CGROUP_DIR);
    fs::create_dir_all(cg_dir)?;

    let mut controllers = Vec::new();
    if memory_max.is_some() {
        controllers.push("memory");
    }
    if pids_max.is_some() {
        controllers.push("pids");
    }

    if !controllers.is_empty() {
        enable_controllers(&controllers)?;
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

pub fn cleanup_cgroup() {
    let _ = fs::remove_dir(CGROUP_DIR);
}

fn enable_controllers(needed: &[&str]) -> io::Result<()> {
    let current = fs::read_to_string(ROOT_SUBTREE_CONTROL).unwrap_or_default();
    let active: Vec<&str> = current.split_whitespace().collect();

    let to_enable: Vec<String> = needed
        .iter()
        .copied()
        .filter(|ctrl| !active.contains(ctrl))
        .map(|ctrl| format!("+{}", ctrl))
        .collect();

    if !to_enable.is_empty() {
        fs::write(ROOT_SUBTREE_CONTROL, to_enable.join(" "))?;
    }

    Ok(())
}