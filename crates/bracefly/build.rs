//! Gives the program its resources on Windows: the icon, the version that
//! Explorer shows, and the application manifest with per-monitor DPI awareness
//! v2, long paths and the common controls of version 6. The resource compiler
//! of the Windows SDK, which compiles the shaders too, makes the first two; the
//! linker embeds the manifest. No outside crate is needed. On macOS all of this
//! stands in the bundle (`scripts/bundle-macos.sh`).
//!
//! On both systems the program also learns from which commit and on which day it was
//! built, and with which Rust, for the section About of its settings. A build for a
//! release learns from its environment where newer ones will be, and the key that they
//! are signed with; this checks both.

#[path = "../bracefly-windows/sdk.rs"]
mod sdk;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// The icon, from this package.
const ICON: &str = "../../assets/icon/bracefly.ico";

/// What the linker of Windows is told for the program alone.
const LINKER: [&str; 9] = [
    // Windows looks for the libraries of the system in its own folder and nowhere else:
    // not beside the program, which can lie among downloads, and not in the folder of
    // the file that starts it.
    "/DEPENDENTLOADFLAG:0x800",
    // The library of Direct3D looks for its own parts beside the program all the same. It
    // comes with its first use, when the program has told Windows that nobody shall
    // (`stand_apart`).
    "/DELAYLOAD:d3d11.dll",
    // Only a screen reader needs UI Automation.
    "/DELAYLOAD:uiautomationcore.dll",
    // And only a new version has a signature to be checked.
    "/DELAYLOAD:bcrypt.dll",
    "delayimp.lib",
    // The program works with the second stack of the processor for return addresses.
    "/CETCOMPAT",
    // As much room for what calls itself as macOS gives: a text can hold quotes in quotes.
    // Only what is used takes memory.
    "/STACK:8388608",
    // Of the runtime of C, whose other half `.cargo/config.toml` puts into the program,
    // this part belongs to Windows, which keeps it up to date.
    "/NODEFAULTLIB:libucrt.lib",
    "/DEFAULTLIB:ucrt.lib",
];

/// The folder of Git for this checkout: `.git` in the root, or what it names there
/// in a worktree of its own.
fn git_folder() -> Option<PathBuf> {
    let place = Path::new("../../.git");
    if place.is_dir() {
        return Some(place.to_path_buf());
    }
    let text = fs::read_to_string(place).ok()?;
    let named = text.strip_prefix("gitdir:")?.trim();
    Some(Path::new("../..").join(named))
}

/// The commit that the checkout stands at, read from the files of Git, because a
/// computer that builds need not have it; empty outside of a repository.
fn commit() -> String {
    let read = || -> Option<String> {
        let own = git_folder()?;
        let head = own.join("HEAD");
        println!("cargo::rerun-if-changed={}", head.display());
        let text = fs::read_to_string(&head).ok()?;
        let Some(name) = text.strip_prefix("ref:").map(str::trim) else {
            return Some(text.trim().to_owned());
        };
        // The branches of a worktree lie with those of the first checkout.
        let common = fs::read_to_string(own.join("commondir")).ok();
        let common = common.map_or(own.clone(), |place| own.join(place.trim()));
        let branch = common.join(name);
        println!("cargo::rerun-if-changed={}", branch.display());
        if let Ok(commit) = fs::read_to_string(&branch) {
            return Some(commit.trim().to_owned());
        }
        let packed = common.join("packed-refs");
        println!("cargo::rerun-if-changed={}", packed.display());
        let text = fs::read_to_string(packed).ok()?;
        let line = text
            .lines()
            .find(|line| line.ends_with(&format!(" {name}")))?;
        Some(line.split(' ').next()?.to_owned())
    };
    let commit = read().unwrap_or_default();
    let is_one = commit.len() >= 40 && commit.bytes().all(|byte| byte.is_ascii_hexdigit());
    commit.get(..7).filter(|_| is_one).unwrap_or("").to_owned()
}

/// The day of the build in Greenwich, as in `2026-12-27`, or the one that
/// `SOURCE_DATE_EPOCH` names for a build that somebody wants to repeat.
fn day() -> String {
    println!("cargo::rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let wanted = env::var("SOURCE_DATE_EPOCH").ok();
    let wanted = wanted.and_then(|text| text.parse::<u64>().ok());
    let now = || SystemTime::now().duration_since(UNIX_EPOCH).ok();
    let seconds = wanted.or_else(|| now().map(|time| time.as_secs()));
    let mut days = seconds.unwrap_or(0) / (24 * 60 * 60);
    let is_leap = |year: u64| {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    };
    let mut year = 1970;
    while days >= 365 + u64::from(is_leap(year)) {
        days -= 365 + u64::from(is_leap(year));
        year += 1;
    }
    let mut month = 1;
    for length in [
        31,
        28 + u64::from(is_leap(year)),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    format!("{year}-{month:02}-{:02}", days + 1)
}

/// The version of Rust that builds the program.
fn compiler() -> String {
    let rustc = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let answer = Command::new(rustc).arg("--version").output();
    let text = answer.map(|answer| String::from_utf8_lossy(&answer.stdout).into_owned());
    let text = text.unwrap_or_default();
    text.split(' ').nth(1).unwrap_or_default().trim().to_owned()
}

/// Looks at what the environment of a build for a release says of newer ones: a wrong
/// address or key would show only once there is one, and then nobody would get it.
fn check_updates() {
    let read = |name: &str| {
        println!("cargo::rerun-if-env-changed={name}");
        env::var(name).unwrap_or_default()
    };
    let (address, key) = (read("BRACEFLY_UPDATES"), read("BRACEFLY_UPDATE_KEY"));
    if address.is_empty() && key.is_empty() {
        return;
    }
    // On this computer a server can do without encryption, for a trial.
    let is_safe = address.starts_with("https://") || address.starts_with("http://localhost");
    assert!(
        is_safe && address.ends_with("/update.txt"),
        "BRACEFLY_UPDATES has to be the https address of update.txt in the newest release, \
         and is {address:?}"
    );
    let is_base64 = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/';
    let digits = key.strip_suffix("==").filter(|digits| digits.len() == 86);
    assert!(
        digits.is_some_and(|digits| digits.bytes().all(is_base64)),
        "BRACEFLY_UPDATE_KEY has to be the public half of the key, 64 bytes in Base64, \
         and is {key:?}"
    );
}

fn main() {
    check_updates();
    for (name, value) in [
        ("BRACEFLY_COMMIT", commit()),
        ("BRACEFLY_DAY", day()),
        ("BRACEFLY_COMPILER", compiler()),
    ] {
        println!("cargo::rustc-env={name}={value}");
    }
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=windows");
    println!("cargo::rerun-if-changed={ICON}");
    println!("cargo::rerun-if-env-changed=WindowsSdkDir");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    // The one place with the version is the manifest of the workspace;
    // Windows counts it in four numbers.
    let version = env::var("CARGO_PKG_VERSION").expect("cargo sets the version");
    let numbers = format!("{},0", version.replace('.', ","));
    let filled = |name: &str| {
        let text = fs::read_to_string(Path::new("windows").join(name)).expect("a file of ours");
        let text = text
            .replace("@VERSION@", &version)
            .replace("@NUMBERS@", &numbers);
        let path = out.join(name);
        fs::write(&path, text).expect("OUT_DIR can be written");
        path
    };
    let resources = out.join("bracefly.res");
    let status = Command::new(sdk::tool("rc.exe"))
        .args(["/nologo", "/i", "../../assets/icon", "/fo"])
        .arg(&resources)
        .arg(filled("bracefly.rc"))
        .status()
        .expect("rc.exe runs");
    assert!(status.success(), "rc.exe failed on windows/bracefly.rc");
    println!("cargo::rustc-link-arg-bins={}", resources.display());
    println!("cargo::rustc-link-arg-bins=/MANIFEST:EMBED");
    println!(
        "cargo::rustc-link-arg-bins=/MANIFESTINPUT:{}",
        filled("bracefly.manifest").display()
    );
    for option in LINKER {
        println!("cargo::rustc-link-arg-bins={option}");
    }
}
