use super::{err, managed, ok, write};
use std::process::Command;

#[test]
fn directory_tree_keeps_traversal_and_read_grants_separate() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    for name in ["tree", "tree-read"] {
        let source = format!("tests/library/{name}.alu");
        std::fs::copy(&source, dir.join(format!("{name}.alu"))).unwrap();
        ok(dir, &["build", &format!("{name}.alu"), "-o", name]);
    }
    assert!(
        Command::new("python3")
            .arg("tests/library/tree.py")
            .arg(dir.join("tree"))
            .arg(dir.join("tree-read"))
            .status()
            .unwrap()
            .success()
    );

    let report = String::from_utf8(ok(dir, &["explain", "--host", "tree.alu"]).stdout).unwrap();
    for request in [
        "FsList.scan",
        "FsOpenRead.descend",
        "FsInspect.beginTree",
        "FsInspect.nextTree",
        "FsInspect.endTree",
    ] {
        assert!(report.contains(&format!("binding {request} ")), "{report}");
    }
    assert!(!report.contains("FsOpenRead.openRead"), "{report}");
    for target in ["wasm32-wasip2", "wasm32-wasip3", "thumbv6m-none-eabi"] {
        err(
            dir,
            &["check", "tree.alu", "--target", target],
            "has no binding",
        );
    }
    let read = include_str!("../library/tree-read.alu");
    let (helpers, entry) = read.split_once("fn main").unwrap();
    for effect in [
        "FsList",
        "FsInspect",
        "Descend",
        "FsOpenRead<Repo>",
        "FsRead<Repo>",
        "FsClose<Repo>",
    ] {
        let entry = entry.replace(&format!("{effect}, "), "");
        write(dir, "missing.alu", &format!("{helpers}fn main{entry}"));
        let error = if effect == "Descend" {
            "FsOpenRead"
        } else {
            effect
        };
        err(dir, &["check", "missing.alu"], error);
    }
    for op in ["beginTree()", "nextTree(1, &mut dest)", "endTree(1)"] {
        write(
            dir,
            "raw.alu",
            &format!(
                "use std::fs::walk::FsInspect;
            fn main() -> Int needs FsInspect {{
                let mut dest = [0u8; 8];
                discard FsInspect.{op};
                0
            }}"
            ),
        );
        err(dir, &["check", "raw.alu"], "directory traversal requires");
    }
}

#[test]
fn directory_tree_policy_checks_each_component_before_open() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let read = r#"use std::fs::{PathPolicy, ReadDir, ReadFile, OpenError, FsOpenRead, FsClose};
        struct Repo implements PathPolicy { const pattern: Bytes = b"**" }
        fn main(argv: &[Bytes], input: &ReadDir<Repo>) -> Int needs FsOpenRead<Repo>, FsClose<Repo>, Stall {
            if argv.len() < 2 { return 2; }
            match input.openRead(argv[1]) {
                Ok(f) => -> Int { discard ReadFile.close(move f); 0 },
                Err(OpenError.Denied) => 1,
                Err(_) => 3,
            }
        }"#;
    write(dir, ".config/inner/item", "secret");
    write(dir, ".gitignore", "");
    std::os::unix::fs::symlink(".config", dir.join("alias")).unwrap();
    std::os::unix::fs::symlink("item", dir.join(".config/inner/link")).unwrap();
    let run = |arg: &str| {
        Command::new(dir.join("read"))
            .env("ALUNAN_DIR_READ_Repo", managed(dir))
            .arg(arg)
            .status()
            .unwrap()
            .code()
    };
    write(dir, "read.alu", read);
    ok(dir, &["build", "read.alu", "-o", "read"]);
    for arg in [".config/inner/item", ".gitignore"] {
        assert_eq!(run(arg), Some(0), "{arg}");
    }
    for arg in [
        "",
        "/",
        "/item",
        ".",
        "..",
        ".config/../.gitignore",
        ".config/./inner/item",
        ".config//inner/item",
        ".config/inner/item/",
        "alias/inner/item",
        ".config/inner/link",
    ] {
        assert_eq!(run(arg), Some(1), "{arg}");
    }
    for literal in [r".config/inner/item\x00suffix", ".config/../.gitignore"] {
        let invalid = read.replace("argv[1]", &format!(r#"b"{literal}""#));
        write(dir, "invalid.alu", &invalid);
        err(
            dir,
            &["check", "invalid.alu"],
            "path does not match Repo.pattern",
        );
    }
    write(dir, "read.alu", &read.replace("**", "*"));
    ok(dir, &["build", "read.alu", "-o", "read"]);
    assert_eq!(run(".gitignore"), Some(1));
    write(
        dir,
        "append.alu",
        &include_str!("../library/file-errors.alu").replace("*/*.log", "**"),
    );
    err(
        dir,
        &["check", "append.alu"],
        "recursive paths require a ReadDir",
    );
}
