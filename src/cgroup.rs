use std::fs;
use std::path::Path;

pub fn setup_cgroup(pid: u32, memory_max: Option<&str>, pids_max: Option<&str>) -> std::io::Result<()> {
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

pub fn cleanup_cgroup() {
    let _ = fs::remove_dir("/sys/fs/cgroup/mini-docker");
}