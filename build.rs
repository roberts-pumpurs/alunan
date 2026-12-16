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
    lalrpop::process_root().unwrap();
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
