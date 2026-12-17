use super::Ty;
use std::fmt::Write;

pub(super) fn native_command(
    c: &mut String,
    entry: usize,
    result: Ty,
    grants: &[String],
    args: &[String],
) {
    c.push_str(
        "int main(int argc, char **argv) {\n    intptr_t status = 2;\n    int failed = 0;\n    if (!bind_standard_streams()) return 2;\n",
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
