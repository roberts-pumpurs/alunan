use std::{fs, process::Command};

const ALUNAN: &str = env!("CARGO_BIN_EXE_alunan");

fn compare(sources: &[&str], expected: &[u8]) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("main.alu");
    let mut baseline = None;
    for source in sources {
        fs::write(&file, source).unwrap();
        let invoke = |action| {
            let out = Command::new(ALUNAN)
                .arg(action)
                .arg(&file)
                .output()
                .unwrap();
            assert!(out.status.success(), "{action}: {out:?}");
            out
        };
        invoke("check");
        let interpreted = invoke("run");
        assert_eq!(interpreted.stdout, expected);
        let c = invoke("dump-c").stdout;
        if let Some(original) = &baseline {
            assert!(original == &c, "generated C changed for {source}");
        } else {
            baseline = Some(c);
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            let exe = dir.path().join("native");
            let build = Command::new(ALUNAN)
                .arg("build")
                .arg(&file)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(build.status.success(), "{build:?}");
            assert_eq!(Command::new(exe).output().unwrap(), interpreted);
        }
    }
}

#[test]
fn label_views_and_method_calls_keep_their_output() {
    let src = include_str!("programs/struct-view.alu");
    let short = src
        .replace("text: text", "text,")
        .replace("bytes(label.text))", "bytes(label.text,),)");
    compare(&[src, &short], b"aa\naa\n");
}

#[test]
fn request_bytes_survive_renaming_either_role_of_host() {
    let handshake = include_str!("../examples/websocket/src/handshake.alu");
    let request = &handshake[handshake.find("pub struct UpgradeRequest").unwrap()
        ..handshake.find("impl UpgradeRequest").unwrap()];
    let src = format!(
        r#"use std::io::*;
use core::uri::{{validHttpHost, validOriginForm}};
{request}
fn main(args: &[Bytes]) -> Int needs Stdout {{
    match upgradeRequest(b"example.org", b"/chat") {{
        Ok(request) => {{
            discard Stdout.write(b"GET ");
            discard Stdout.write(request.path);
            discard Stdout.write(b" HTTP/1.1\r\nHost: ");
            discard Stdout.write(request.host);
            discard Stdout.write(b"\r\n");
            0
        }},
        Err(_) => 1,
    }}
}}"#
    );
    let short = src.replace("host: host, path: path", "host, path");
    assert_ne!(src, short);
    let parameter = short
        .replace("upgradeRequest(host:", "upgradeRequest(server:")
        .replace("from { host,", "from { server,")
        .replace("host.len()", "server.len()")
        .replace("validHttpHost(host)", "validHttpHost(server)")
        .replace("UpgradeRequest { host,", "UpgradeRequest { host: server,");
    let field = short
        .replace("UpgradeRequest { host:", "UpgradeRequest { server:")
        .replace("UpgradeRequest { host,", "UpgradeRequest { server: host,")
        .replace("request.host", "request.server");
    let expected = b"GET /chat HTTP/1.1\r\nHost: example.org\r\n";
    compare(&[&src, &short, &parameter], expected);
    compare(
        &[
            &field.replace("server: host, path }", "server: host, path: path }"),
            &field,
        ],
        expected,
    );
}

#[test]
fn fields_run_once_in_source_order_and_store_in_declaration_order() {
    let src = r#"use std::io::*;
struct Row { first: Bytes, middle: Bytes, last: Bytes }
fn log(value: Bytes) -> Bytes from value needs Stdout {
    discard Stdout.line(value);
    value
}
fn main(args: &[Bytes]) -> Int needs Stdout {
    let middle = b"B";
    let row = Row { last: log(b"C"), middle: middle, first: log(b"A") };
    discard Stdout.line(row.first);
    discard Stdout.line(row.middle);
    discard Stdout.line(row.last);
    0
}"#;
    compare(
        &[src, &src.replace("middle: middle", "middle")],
        b"C\nA\nA\nB\nC\n",
    );
}

#[test]
fn an_import_cannot_supply_a_missing_local() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("src")).unwrap();
    fs::write(
        dir.path().join("alunan.toml"),
        "[package]\nname='request'\nversion='1.0.0'\n",
    )
    .unwrap();
    let source = "mod other { pub fn host() -> Bool { true } }
use other::host;
struct Flag { host: Bool }
fn main() -> Unit {
    let flag = Flag { host, };
}";
    fs::write(dir.path().join("src/main.alu"), source).unwrap();
    for action in ["check", "build", "run"] {
        let out = Command::new(ALUNAN)
            .current_dir(dir.path())
            .arg(action)
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{error}");
        assert!(
            error.contains("unknown variable `host`") && error.contains("main.alu:5:23"),
            "{error}"
        );
    }
}
