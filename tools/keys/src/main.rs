//! `keys <folder>`: writes an installation's authority, its servers' certificates, `conductor`'s
//! request keys and the engine's own key into the folder, unless it already holds them.

use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [folder] = arguments.as_slice() else {
        anyhow::bail!("use `keys <folder>`");
    };
    keys::write(&PathBuf::from(folder))?;
    Ok(())
}
