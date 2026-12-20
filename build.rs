use std::{env, fs, path::Path, process::Command};

fn fingerprint(path: &Path, hash: &mut blake3::Hasher) {
    if path.is_dir() {
        let mut files: Vec<_> = fs::read_dir(path)
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        files.sort();
        for file in files {
            fingerprint(&file, hash);
        }
    } else {
        hash.update(path.as_os_str().as_encoded_bytes());
        hash.update(blake3::hash(&fs::read(path).unwrap()).as_bytes());
    }
}

fn main() {
    println!(
        "cargo:rustc-env=ALUNAN_TARGET={}",
        env::var("TARGET").unwrap()
    );
    lalrpop::process_src().unwrap();
    if env::var("TARGET").unwrap() == "aarch64-apple-darwin" {
        build_llvm_runtime();
    }
    // The disk cache uses Rust's derived Hash within a single compiler
    // version. A toolchain change can also change the encoding.
    let mut hash = blake3::Hasher::new();
    for path in ["src", "Cargo.toml", "Cargo.lock", "build.rs"] {
        println!("cargo:rerun-if-changed={path}");
        fingerprint(Path::new(path), &mut hash);
    }
    let rustc = Command::new(env::var_os("RUSTC").unwrap())
        .arg("-Vv")
        .output()
        .unwrap();
    assert!(rustc.status.success());
    hash.update(&rustc.stdout);
    hash.update(env::var("TARGET").unwrap().as_bytes());
    println!("cargo:rustc-env=ALUNAN_CHECKER={}", hash.finalize());
}

fn build_llvm_runtime() {
    let out = std::path::PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let runtime = "src/adr_0039_native_backend/llvm/runtime.rs";
    let status = Command::new(env::var_os("RUSTC").unwrap())
        .args([
            "--crate-type=lib",
            "--target",
            "aarch64-apple-darwin",
            "--edition=2024",
            "--emit=llvm-ir",
            "-Cpanic=abort",
            "-O",
            runtime,
            "-o",
        ])
        .arg(out.join("runtime.ll"))
        .status()
        .unwrap();
    assert!(status.success(), "LLVM runtime build failed");
    // LLVM 23 cannot lower Apple Clang's __chkstk_darwin probe attribute.
    for name in ["managed", "platform", "network"] {
        let source = format!("src/adr_0039_native_backend/llvm/{name}.c");
        let status = Command::new("/usr/bin/clang")
            .args([
                "--target=arm64-apple-macos",
                "-O2",
                "-emit-llvm",
                "-S",
                "-fno-stack-check",
                &source,
                "-o",
            ])
            .arg(out.join(format!("{name}.ll")))
            .status()
            .unwrap();
        assert!(status.success(), "building LLVM runtime {name}");
    }
}
