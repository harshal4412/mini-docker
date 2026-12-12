use nix::mount::{mount, MsFlags};
use std::fs;

pub fn setup_overlay() -> std::io::Result<()> {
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