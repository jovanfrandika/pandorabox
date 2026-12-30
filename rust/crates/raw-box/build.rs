//! aureliano-raw -> WebAssembly without imports -> Rust without unsafe code.
use std::path::{Path, PathBuf};
use std::process::Command;
use wasm2rs::{FileContent, SplitOptions, TranspileOptions, Transpiler};

const TARGET: &str = "wasm32-unknown-unknown";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    for of in ["raw", "raw-guest", "raw-broken", "raw-facts", "colour"] {
        println!("cargo:rerun-if-changed=../{of}");
    }
    println!("cargo:rerun-if-changed=../../Cargo.lock");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    translate(&build("aureliano-raw-guest", &out), &out.join("guest"));
    if std::env::var_os("CARGO_FEATURE_BROKEN").is_some() {
        translate(&build("aureliano-raw-broken", &out), &out.join("broken"));
    }
}

fn build(package: &str, out: &Path) -> Vec<u8> {
    let home = std::env::var("CARGO_HOME").unwrap_or_default();
    let flags = [
        // It cannot have more than this, whatever a photo says.
        "-Clink-arg=--max-memory=3221225472".to_string(),
        "-Cstrip=symbols".into(),
        // Not where it was built, or by whom.
        format!("--remap-path-prefix={home}=cargo"),
        format!("--remap-path-prefix={}=engine", Path::new("../..").canonicalize().unwrap().display()),
    ];
    let target = out.join("wasm");
    let mut cargo = Command::new(std::env::var_os("CARGO").unwrap());
    cargo
        .args(["build", "--release", "--locked", "--target", TARGET, "-p", package, "--target-dir"])
        .arg(&target);
    // What the build around this one was told is not for this one.
    for (name, _) in std::env::vars_os() {
        let n = name.to_string_lossy();
        if n.starts_with("CARGO_PROFILE_")
            || n.starts_with("CARGO_BUILD_")
            || ["RUSTFLAGS", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CLIPPY_ARGS"].contains(&&*n)
        {
            cargo.env_remove(&name);
        }
    }
    let ok = cargo.env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f")).status().is_ok_and(|s| s.success());
    assert!(ok, "{package} was not built. Is the target there? rustup target add {TARGET}");
    let name = package.replace('-', "_") + ".wasm";
    std::fs::read(target.join(TARGET).join("release").join(name)).unwrap()
}

fn translate(wasm: &[u8], to: &Path) {
    let _ = std::fs::remove_dir_all(to);
    std::fs::create_dir_all(to).unwrap();
    let options = TranspileOptions::default()
        .with_fuel(true)
        .with_epoch(true)
        .with_call_depth_limit(Some(1000))
        .with_named_exports(true);
    let split = SplitOptions {
        funcs_per_file: 60,
        max_bytes_per_file: 0,
    };
    Transpiler::new(options)
        .with_split(split)
        .with_data_files(true)
        .run(wasm, |file| {
            let bytes = match file.content {
                // wasm2rs 0.8.1 writes this where a value is not used, and Rust does not take it.
                FileContent::Text(t) => weighed(&t.replace("let mut _: ", "let _: ")).into_bytes(),
                FileContent::Bytes(b) => b,
                _ => unreachable!("a new kind of file"),
            };
            std::fs::write(to.join(file.name), bytes).unwrap();
            Ok(())
        })
        .unwrap();
}

/// wasm2rs counts loops and calls, not how much one copy or fill moves. Here that counts
/// too, one for every 8 bytes, or a loop of huge copies could run for hours.
fn weighed(text: &str) -> String {
    const COUNT: &str = "self.fuel = self.fuel.checked_sub(u64::from(len / 8)).unwrap_or_else(|| trap_out_of_fuel());";
    let heads = [
        "fn memory_fill(&mut self, dest: u32, val: i32, len: u32) {\n",
        "fn memory_copy(&mut self, dest: u32, src: u32, len: u32) {\n",
    ];
    let out = heads
        .iter()
        .fold(text.to_string(), |t, head| t.replace(head, &format!("{head}        {COUNT}\n")));
    // Another version could write them in another way, or a decoder could have others.
    let bulk = [
        "memory_fill",
        "memory_copy",
        "memory_init",
        "table_fill",
        "table_copy",
        "table_init",
        "table_grow",
    ];
    let found: usize = bulk.iter().map(|b| out.matches(&format!("fn {b}")).count()).sum();
    assert_eq!(found, out.matches(COUNT).count(), "a copy or a fill is not counted");
    out
}
