//! Finds the tools of the Windows SDK for the build scripts of the workspace:
//! fxc.exe, which compiles the shaders of this crate, and rc.exe, which
//! compiles the resources of the program.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// The tool `name` of the newest Windows SDK: from the folder a developer
/// prompt names in `WindowsSdkDir`, or else from the folder where the SDK
/// installs.
pub(crate) fn tool(name: &str) -> PathBuf {
    let roots = [
        env::var_os("WindowsSdkDir").map(PathBuf::from),
        Some(PathBuf::from(r"C:\Program Files (x86)\Windows Kits\10")),
    ];
    roots
        .into_iter()
        .flatten()
        .find_map(|root| newest(&root.join("bin"), name))
        .unwrap_or_else(|| panic!("Bracefly is built with {name}; install the Windows SDK"))
}

/// The tool `name` below `bin` in the folder with the highest version.
fn newest(bin: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(bin)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let version: Vec<u32> = entry
                .file_name()
                .to_str()?
                .split('.')
                .map(str::parse)
                .collect::<Result<_, _>>()
                .ok()?;
            let tool = entry.path().join("x64").join(name);
            tool.is_file().then_some((version, tool))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, tool)| tool)
}
