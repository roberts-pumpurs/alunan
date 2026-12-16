// Give each position a distinct byte. Membership in the saved slice
// predicts a conflict without doing offset arithmetic. Batch the valid
// cases so the native test only needs to build one executable.
pub fn suite(mut reject: impl FnMut(&str, usize)) -> (String, String) {
    let mut functions = String::from("use std::io::*;\n");
    let mut calls = String::new();
    let mut output = String::new();
    let mut id = 0;
    for start in 0..=3 {
        for end in start..=3 {
            let outer = &b"abc"[start..end];
            for lo in 0..=outer.len() {
                for hi in lo..=outer.len() {
                    let child = &outer[lo..hi];
                    for index in 0..3 {
                        let mut data = *b"abc";
                        let function = format!(
                            "fn test{id}() -> Unit needs Stdout {{
    let mut data = [b'a'; 3];
    data[1] = b'b';
    data[2] = b'c';
    let outer = &data[{start}..{end}];
    let child = &outer[{lo}..{hi}];
    let alias = child;
    data[{index}] = b'X';
    discard Stdout.line(alias);
    discard Stdout.line(&data[0..3]);
}}\n"
                        );
                        if child.contains(&data[index]) {
                            reject(&function, index);
                            continue;
                        }
                        data[index] = b'X';
                        functions.push_str(&function);
                        calls.push_str(&format!("    test{id}();\n"));
                        output.push_str(std::str::from_utf8(child).unwrap());
                        output.push('\n');
                        output.push_str(std::str::from_utf8(&data).unwrap());
                        output.push('\n');
                        id += 1;
                    }
                }
            }
        }
    }
    functions.push_str(&format!(
        "fn main(argv: &[Bytes]) -> Int needs Stdout {{\n{calls}    0\n}}"
    ));
    (functions, output)
}
