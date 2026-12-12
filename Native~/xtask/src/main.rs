//! `cargo xtask`: builds nox_panel for each target and stores the binary in
//! `<out>/<os>/<arch>/` (ex. windows/x64/uwin.dll).
//!
//!   cargo xtask list
//!   cargo xtask build windows-x64
//!   cargo xtask build host
//!
//! Why not a build.rs? A build.rs runs BEFORE the lib is compiled: it would copy
//! the binary from the previous build (and nothing at all on the first one).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{exit, Command};

const LIB: &str = "nox_panel";
/// Relative to the workspace root (the `Native~` folder). Overridable with --out or UWIN_OUT.
const DEFAULT_OUT: &str = "../Plugins";

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Dll,
    So,
    Static,
}

impl Kind {
    fn file(self) -> String {
        match self {
            Kind::Dll => format!("{LIB}.dll"),
            Kind::So => format!("lib{LIB}.so"),
            Kind::Static => format!("lib{LIB}.a"),
        }
    }

    fn out_file(self) -> String {
        match self {
            Kind::Dll => format!("{LIB}.dll"),
            Kind::So => format!("{LIB}.so"),
            Kind::Static => format!("{LIB}.a"),
        }
    }

    fn crate_type(self) -> &'static str {
        if self == Kind::Static {
            "staticlib"
        } else {
            "cdylib"
        }
    }
}

#[derive(Clone, Copy)]
enum Tool {
    /// `cargo rustc --crate-type …`
    Cargo,
    /// Linux : `cargo rustc` depuis Linux, sinon `cargo zigbuild` (cargo-zigbuild + Zig).
    Linux,
}

struct Target {
    name: &'static str,
    os: &'static str,
    arch: &'static str,
    triple: &'static str,
    kind: Kind,
    tool: Tool,
    /// Host systems this target can be built from.
    hosts: &'static [&'static str],
}

const WIN: &[&str] = &["windows"];
const ANY: &[&str] = &["windows", "linux"];

const TARGETS: &[Target] = &[
    Target {
        name: "windows-x64",
        os: "windows",
        arch: "x64",
        triple: "x86_64-pc-windows-msvc",
        kind: Kind::Dll,
        tool: Tool::Cargo,
        hosts: WIN,
    },
    Target {
        name: "windows-x86",
        os: "windows",
        arch: "x86",
        triple: "i686-pc-windows-msvc",
        kind: Kind::Dll,
        tool: Tool::Cargo,
        hosts: WIN,
    },
    Target {
        name: "windows-arm64",
        os: "windows",
        arch: "arm64",
        triple: "aarch64-pc-windows-msvc",
        kind: Kind::Dll,
        tool: Tool::Cargo,
        hosts: WIN,
    },
    Target {
        name: "linux-x64",
        os: "linux",
        arch: "x64",
        triple: "x86_64-unknown-linux-gnu",
        kind: Kind::So,
        tool: Tool::Linux,
        hosts: ANY,
    },
    Target {
        name: "linux-arm64",
        os: "linux",
        arch: "arm64",
        triple: "aarch64-unknown-linux-gnu",
        kind: Kind::So,
        tool: Tool::Linux,
        hosts: ANY,
    },
];

struct Ctx {
    root: PathBuf,
    out: PathBuf,
    release: bool,
    rustup: bool,
}

fn die(msg: &str) -> ! {
    eprintln!("erreur : {msg}");
    exit(1)
}

fn host() -> &'static str {
    env::consts::OS
}

fn can_build(t: &Target) -> bool {
    t.hosts.contains(&host())
}

fn find(name: &str) -> Option<&'static Target> {
    TARGETS.iter().find(|t| t.name == name)
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root not found")
        .to_path_buf()
}

fn target_dir(root: &Path) -> PathBuf {
    env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"))
}

fn cargo() -> Command {
    Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
}

fn run(mut c: Command) -> Result<(), String> {
    eprintln!("$ {c:?}");
    match c.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("failed ({s})")),
        Err(e) => Err(format!("could not start: {e}")),
    }
}

fn rustup_target_add(triple: &str) -> Result<(), String> {
    let mut c = Command::new("rustup");
    c.args(["target", "add", triple]);
    run(c)
}

fn main() {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let cmd = if args.is_empty() {
        "help".to_string()
    } else {
        args.remove(0)
    };
    match cmd.as_str() {
        "list" => list(),
        "build" => build_cmd(args),
        _ => help(),
    }
}

fn help() {
    println!(
        "cargo xtask list                      lists the targets and what this OS can build
cargo xtask build <target>...         builds and copies into <out>/<os>/<arch>/
cargo xtask build host                every target buildable from this OS

options:
  --out <folder>     output folder (default: {DEFAULT_OUT}, or the UWIN_OUT variable)
  --debug            use the debug profile instead of release
  --no-rustup        do not run `rustup target add`

examples:
  cargo xtask build windows-x64
  cargo xtask build linux-x64 --out ../other/folder"
    );
}

fn list() {
    println!(
        "{:<16} {:<16} {:<30} {}",
        "TARGET", "OUTPUT", "RUST TRIPLE", "BUILDABLE HERE?"
    );
    for t in TARGETS {
        let here = if can_build(t) {
            if matches!(t.tool, Tool::Linux) && host() != "linux" {
                "yes (through cargo-zigbuild + zig)".to_string()
            } else {
                "yes".to_string()
            }
        } else {
            format!("no (requires {})", t.hosts.join("/"))
        };
        println!(
            "{:<16} {:<16} {:<30} {}",
            t.name,
            format!("{}/{}", t.os, t.arch),
            t.triple,
            here
        );
    }
    println!("\ncurrent host: {}", host());
}

fn build_cmd(args: Vec<String>) {
    let mut release = true;
    let mut rustup = true;
    let mut out: Option<PathBuf> = env::var_os("UWIN_OUT").map(PathBuf::from);
    let mut names: Vec<String> = Vec::new();

    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--debug" => release = false,
            "--no-rustup" => rustup = false,
            "--out" => match it.next() {
                Some(p) => out = Some(PathBuf::from(p)),
                None => die("--out expects a folder"),
            },
            _ => names.push(a),
        }
    }
    if names.is_empty() {
        die("give at least one target (see: cargo xtask list)");
    }

    let root = workspace_root();
    let out = match out {
        Some(p) if p.is_absolute() => p,
        Some(p) => env::current_dir().unwrap_or_else(|_| root.clone()).join(p),
        None => root.join(DEFAULT_OUT),
    };
    let ctx = Ctx {
        root,
        out,
        release,
        rustup,
    };

    let mut jobs: Vec<String> = Vec::new();
    for n in names {
        if n == "host" {
            for t in TARGETS.iter().filter(|t| can_build(t)) {
                jobs.push(t.name.to_string());
            }
        } else {
            jobs.push(n);
        }
    }
    let mut seen = std::collections::HashSet::new();
    jobs.retain(|j| seen.insert(j.clone()));

    let mut failed: Vec<String> = Vec::new();
    for j in &jobs {
        let res = match find(j) {
            Some(t) => build_one(t, &ctx).and_then(|src| install(&src, &ctx, t.os, t.arch, t.kind)),
            None => Err(format!("unknown target \"{j}\" (see: cargo xtask list)")),
        };
        match res {
            Ok(p) => println!("OK {j} -> {}", p.display()),
            Err(e) => {
                eprintln!("ERROR {j}: {e}");
                failed.push(j.clone());
            }
        }
    }

    if !failed.is_empty() {
        eprintln!("\nfailures: {}", failed.join(", "));
        exit(1);
    }
}

/// Builds one target and returns the artifact path produced inside `target/`.
fn build_one(t: &Target, ctx: &Ctx) -> Result<PathBuf, String> {
    if !can_build(t) {
        return Err(format!(
            "{} se compile depuis {} (hote actuel : {})",
            t.name,
            t.hosts.join("/"),
            host()
        ));
    }
    let profile = if ctx.release { "release" } else { "debug" };

    match t.tool {
        Tool::Cargo => {
            if ctx.rustup {
                if let Err(e) = rustup_target_add(t.triple) {
                    eprintln!("avertissement rustup : {e}");
                }
            }
            let mut c = cargo();
            c.current_dir(&ctx.root).args([
                "rustc",
                "--lib",
                "--target",
                t.triple,
                "--crate-type",
                t.kind.crate_type(),
            ]);
            if ctx.release {
                c.arg("--release");
            }
            run(c)?;
        }
        Tool::Linux => {
            if host() == "linux" {
                cargo_rustc(t, ctx)?;
            } else {
                cargo_zigbuild(t, ctx)?;
            }
        }
    }

    let src = target_dir(&ctx.root)
        .join(t.triple)
        .join(profile)
        .join(t.kind.file());
    if src.exists() {
        Ok(src)
    } else {
        Err(format!("artefact introuvable : {}", src.display()))
    }
}

fn cargo_rustc(t: &Target, ctx: &Ctx) -> Result<(), String> {
    if ctx.rustup {
        if let Err(e) = rustup_target_add(t.triple) {
            eprintln!("avertissement rustup : {e}");
        }
    }
    let mut c = cargo();
    c.current_dir(&ctx.root).args([
        "rustc",
        "--lib",
        "--target",
        t.triple,
        "--crate-type",
        t.kind.crate_type(),
    ]);
    if ctx.release {
        c.arg("--release");
    }
    run(c)
}

/// Linux cross-compilation from Windows. The `.2.17` suffix pins the minimum glibc.
fn cargo_zigbuild(t: &Target, ctx: &Ctx) -> Result<(), String> {
    if ctx.rustup {
        if let Err(e) = rustup_target_add(t.triple) {
            eprintln!("avertissement rustup : {e}");
        }
    }
    let mut c = cargo();
    c.current_dir(&ctx.root)
        .args(["zigbuild", "--lib", "--target"])
        .arg(format!("{}.2.17", t.triple));
    if ctx.release {
        c.arg("--release");
    }
    run(c).map_err(|e| format!("{e} (requires `cargo install cargo-zigbuild` and Zig)"))
}

fn install(src: &Path, ctx: &Ctx, os: &str, arch: &str, kind: Kind) -> Result<PathBuf, String> {
    let dir = ctx.out.join(os).join(arch);
    fs::create_dir_all(&dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    let dst = dir.join(kind.out_file());
    fs::copy(src, &dst).map_err(|e| format!("copying to {}: {e}", dst.display()))?;
    Ok(dst)
}
