use crate::{allocation::Allocator, compiler::compile, stream::Failure};
use std::io;

const PATHS: &str = include_str!("../../tests/programs/scoped-paths.alu");

struct NoHeap;
impl Allocator for NoHeap {
    fn allocate(&mut self, _: usize) -> Result<Vec<u8>, Failure> {
        panic!("the matcher requested an allocation")
    }

    fn free(&mut self, _: Vec<u8>) {
        panic!("the matcher released storage")
    }
}

// Use the directory and stem definition from the Dafny model. The Alunan
// matcher instead walks a pattern and compares bytes around the wildcard.
fn reports(raw: &[u8]) -> usize {
    let Some(path) = raw.strip_suffix(b".log") else {
        return 0;
    };
    let mut parts = path.split(|&byte| byte == b'/');
    let valid = |x: &[u8]| !x.is_empty() && x[0] != b'.' && !x.contains(&0);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(dir), Some(stem), None) if valid(dir) && valid(stem) => {
            1 + usize::from(dir == b"security")
        }
        _ => 0,
    }
}

#[test]
fn scoped_paths_compare_directory_stem_and_suffix_bytes_without_guest_allocation() {
    let program = compile(PATHS).unwrap();
    let check = |raw: &[u8]| {
        let n = reports(raw);
        let matches = crate::adr_0029_scoped_io::append::matches;
        assert_eq!(matches(b"*/*.log", raw), n > 0, "{raw:?}");
        assert_eq!(matches(b"security/*.log", raw), n == 2, "{raw:?}");
        let mut out = vec![];
        let mut err = vec![];
        let status = program.command(
            &[b"paths", raw],
            &mut io::empty(),
            &mut out,
            &mut err,
            &mut NoHeap,
        );
        assert_eq!(status, Some(u8::from(n == 0)), "{raw:?}");
        assert_eq!(out, [raw, b"\n"].concat().repeat(n), "{raw:?}");
        assert!(err.is_empty());
    };
    for base in [b"x/y.log".as_slice(), b"security/app.log"] {
        for pos in 0..base.len() {
            let mut raw = base.to_vec();
            for byte in 0..=255 {
                raw[pos] = byte;
                check(&raw);
            }
        }
    }
    let parts: &[&[u8]] = &[
        b"",
        b".",
        b"..",
        b".abc",
        b"x",
        b"x.",
        b"security",
        b"\xff",
        b"x/y",
        b"\x00",
        b"x\x00",
    ];
    for &dir in parts {
        for &stem in parts {
            for suffix in [b".log".as_slice(), b".LOG", b"", b".log/"] {
                check(&[dir, b"/", stem, suffix].concat());
            }
        }
    }
}

#[test]
fn scoped_paths_check_literals_and_invalidate_a_changed_view() {
    let stale = include_str!("../../tests/programs/scoped-path-stale.alu");
    let err = compile(stale).err().unwrap();
    assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
    compile(&stale.replace(
        "        data[0] = b'y';\n        report(saved);",
        "        report(saved);\n        data[0] = b'y';",
    ))
    .unwrap();
    for (old, new, reason) in [
        (
            "api/hits.log",
            "api/config.toml",
            "pathMatches<Logs> rejects this byte literal",
        ),
        (
            "api/hits.log",
            "api/h\\x00its.log",
            "pathMatches<Logs> rejects this byte literal",
        ),
        (
            "*/*.log",
            "**/*.log",
            "pathMatches<Logs> rejects this byte literal",
        ),
        (
            "report<Logs>(raw);",
            "if raw.len() > 0 { report<Logs>(&raw[0..raw.len()-1]); }",
            "cannot prove pathMatches<Logs>",
        ),
    ] {
        let err = compile(&PATHS.replace(old, new))
            .err()
            .unwrap_or_else(|| panic!("accepted {new}"));
        assert!(err.message.contains(reason), "{err:?}");
    }
}
