use super::{Program, Signature, Ty, ty};
use std::fmt::Write;

#[derive(PartialEq)]
pub(super) enum Protocol {
    Command,
    Stream,
    Lines,
}

pub(super) fn select(program: &Program) -> Result<(usize, Protocol), &'static str> {
    if let Some(i) = program.command {
        Ok((i, Protocol::Command))
    } else if let Some(i) = program.stream_entry(1) {
        Ok((i, Protocol::Stream))
    } else {
        Ok((program.reporter_entry()?, Protocol::Lines))
    }
}

pub(super) fn native_command(
    c: &mut String,
    entry: usize,
    result: Ty,
    grants: &[String],
    args: &[String],
) {
    c.push_str(
        "int main(int argc, char **argv) {\n    intptr_t status = 2;\n    int failed = 0;\n",
    );
    // A setup failure enters the cleanup chain at the last acquired owner.
    let mut unwind = String::from("return 2");
    for (i, key) in grants.iter().enumerate() {
        writeln!(c, "    int root{i} = directory_grant(\"{key}\");").unwrap();
        writeln!(c, "    if (root{i} < 0) {unwind};").unwrap();
        unwind = format!("goto release_root{i}");
    }
    writeln!(c, "    if (!prepare_host()) {unwind};").unwrap();
    let assign = if result == Ty::Int { "status = " } else { "" };
    writeln!(c, "    {assign}f{entry}({});", args.join(", ")).unwrap();
    if result == Ty::Unit {
        c.push_str("    status = 0;\n");
    }
    if result != Ty::Never {
        c.push_str("    failed = finish_host();\n");
    }
    for i in (0..grants.len()).rev() {
        writeln!(c, "release_root{i}:\n    if (close(root{i})) failed = 1;").unwrap();
    }
    c.push_str("    return !failed && status >= 0 && status <= 255 ? (int)status : 2;\n}\n");
}

pub(super) fn pattern(c: &mut String, protocol: Protocol, entry: usize, sig: &Signature) {
    // Match Rust's ErrorKind messages for host errno values. Darwin's
    // errno range fits in a byte. A declared ReadError.Failed uses zero.
    c.push_str("static const char *io_error(size_t code) {\n    switch (code) {\n");
    let unknown = std::io::Error::from_raw_os_error(i32::MAX).kind();
    for code in 1..=u8::MAX {
        let kind = std::io::Error::from_raw_os_error(code.into()).kind();
        if kind != unknown {
            writeln!(c, "    case {code}: return \"{kind}\";").unwrap();
        }
    }
    writeln!(c, "    default: return \"{unknown}\";\n    }}\n}}").unwrap();
    c.push_str(include_str!("pattern.c"));
    if protocol == Protocol::Lines {
        c.push_str(include_str!("lines.c"));
    }
    c.push_str(
        r#"
int main(int argc, char **argv) {
    signal(SIGPIPE, SIG_IGN);
    if (argc != 2) return fail("this entry point expects one pattern");
    Bytes pattern = argument((Arguments){argv, (size_t)argc}, 1);
    if (!pattern.len || memchr(pattern.data, '\n', pattern.len))
        return fail("expected a nonempty pattern without a newline");
"#,
    );
    match protocol {
        Protocol::Command => unreachable!(),
        Protocol::Stream => {
            let allocator = if sig.params.len() == 2 {
                ", &system_allocator"
            } else {
                ""
            };
            writeln!(
                c,
                "    {} result = f{entry}(pattern{allocator});",
                ty(sig.result)
            )
            .unwrap();
            c.push_str("    return result.error ? failed_result(result.error, result.value) : !result.value;\n");
        }
        Protocol::Lines => writeln!(c, "    return run_lines(f{entry}, pattern);").unwrap(),
    }
    c.push_str("}\n");
}
