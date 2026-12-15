use crate::{adr_0000_first_compiler, compiler};
use std::{env, fs, path::Path};

pub fn command() -> Result<u8, String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (path, pattern) = match args.as_slice() {
        [cmd, path] if cmd == "check" => (path, None),
        [cmd, path, pattern] if cmd == "run" => (path, Some(pattern)),
        _ => return Err("usage: alunan check FILE | alunan run FILE PATTERN".into()),
    };
    let name = Path::new(path).to_string_lossy();
    let source = fs::read_to_string(path).map_err(|e| format!("{name}: {e}"))?;
    let program = compiler::compile(&source).map_err(|e| e.render(&name, &source))?;
    match pattern {
        None => Ok(0),
        Some(pattern) => adr_0000_first_compiler::run(&program, pattern.as_encoded_bytes()),
    }
}
