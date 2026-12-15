use crate::{
    adr_0000_first_compiler, adr_0039_native_backend as native,
    adr_0040_compiler_distribution as distribution, compiler,
};
use std::{env, fs, path::Path};

pub fn command() -> Result<u8, String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let usage = "usage: alunan check FILE [--trace] | run FILE [ARGS...] | dump-ir FILE | dump-c FILE | build FILE -o OUTPUT [--trace]";
    let [cmd, path, rest @ ..] = args.as_slice() else {
        return Err(usage.into());
    };
    let path = Path::new(path);
    let name = path.to_string_lossy();
    let source = fs::read_to_string(path).map_err(|e| format!("{name}: {e}"))?;
    let trace = (cmd == "check" && matches!(rest,[flag] if flag=="--trace"))
        || (cmd == "build" && matches!(rest,[_,_,flag] if flag=="--trace"));
    let cache = crate::adr_0038_cache_lifetime::Cache::for_source(path);
    let program = compiler::compile_saved(&source, trace, cache.as_ref())
        .map_err(|e| e.render(&name, &source))?;
    match (cmd.to_str(), rest) {
        (Some("check"), _) if rest.is_empty() || trace => {}
        (Some("run"), _) => {
            return adr_0000_first_compiler::run(
                &program,
                &args[1..]
                    .iter()
                    .map(|arg| arg.as_encoded_bytes())
                    .collect::<Vec<_>>(),
            );
        }
        (Some("dump-ir"), []) => print!("{}", program.dump(&source)),
        (Some("dump-c"), []) => print!("{}", native::emit(&program, &source)?),
        (Some("build"), [flag, out, opts @ ..])
            if flag == "-o" && (opts.is_empty() || matches!(opts,[arg] if arg=="--trace")) =>
        {
            let out = Path::new(out);
            if out.exists() && fs::canonicalize(out).ok() == fs::canonicalize(path).ok() {
                return Err("build output cannot replace the source file".into());
            }
            distribution::build(&native::emit(&program, &source)?, out, !opts.is_empty())?;
        }
        _ => return Err(usage.into()),
    }
    Ok(0)
}
