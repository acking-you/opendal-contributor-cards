//! `cargo xtask web`: the browser half, into `target/web` (cargo, then
//! wasm-bindgen, then wasm-opt when it is installed).
//! `cargo xtask dist`: that, then `cards build`.
//! `cargo xtask serve`: that, then `cards serve`.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn run(cmd: &mut Command) -> Result<(), String> {
    let shown = format!("{cmd:?}");
    let status = cmd
        .stdin(Stdio::null())
        .status()
        .map_err(|e| format!("could not run {shown}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{shown} failed ({status})"))
    }
}

fn has(tool: &str) -> bool {
    Command::new(tool)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn web(debug: bool) -> Result<(), String> {
    let root = root();
    let profile = if debug { "dev" } else { "wasm-release" };
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    run(Command::new(&cargo).current_dir(&root).args([
        "build",
        "--package",
        "cards-web",
        "--target",
        "wasm32-unknown-unknown",
        "--profile",
        profile,
    ]))?;
    let dir = if debug { "debug" } else { "wasm-release" };
    let wasm = root
        .join("target/wasm32-unknown-unknown")
        .join(dir)
        .join("cards_web.wasm");
    let out = root.join("target/web");
    if !has("wasm-bindgen") {
        return Err(
            "wasm-bindgen is not installed: cargo install wasm-bindgen-cli --version 0.2.130"
                .into(),
        );
    }
    run(Command::new("wasm-bindgen")
        .arg("--target")
        .arg("web")
        .arg("--no-typescript")
        .arg("--out-dir")
        .arg(&out)
        .arg(&wasm))?;
    let bg = out.join("cards_web_bg.wasm");
    if !debug && has("wasm-opt") {
        run(Command::new("wasm-opt")
            .args([
                "-O3",
                "--enable-bulk-memory",
                "--enable-nontrapping-float-to-int",
                "--enable-sign-ext",
                "--enable-mutable-globals",
                "--enable-reference-types",
            ])
            .arg(&bg)
            .arg("-o")
            .arg(&bg))?;
    } else if !debug {
        eprintln!(
            "wasm-opt not found; the module is larger than it could be (brew install binaryen)"
        );
    }
    let size = std::fs::metadata(&bg).map(|m| m.len()).unwrap_or(0);
    println!("web: {} ({:.0} KB)", out.display(), size as f64 / 1024.0);
    Ok(())
}

fn cards(args: &[&str]) -> Result<(), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    run(Command::new(cargo)
        .current_dir(root())
        .args([
            "run",
            "--release",
            "--package",
            "cards-cli",
            "--bin",
            "cards",
            "--",
        ])
        .args(args))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let debug = args.iter().any(|a| a == "--debug");
    let result = match args.first().map(String::as_str) {
        Some("web") => web(debug),
        Some("dist") => web(debug).and_then(|()| cards(&["build"])),
        Some("serve") => web(debug)
            .and_then(|()| cards(&["build"]))
            .and_then(|()| cards(&["serve"])),
        _ => Err("usage: cargo xtask <web|dist|serve> [--debug]".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::FAILURE
        }
    }
}
