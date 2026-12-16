use crate::{
    aliases::Aliases,
    data::{Signature, Ty},
    diagnostic::{Error, Result},
};

// Module resolution preserves the name only for a binary's own root function.
pub fn check(main: &Signature, aliases: &Aliases) -> Result<()> {
    let fail = |message| Error::new(main.span.clone(), message);
    if !main.predicates.is_empty() || !main.limits.is_empty() {
        return Err(fail(
            "host arguments must be validated by the entry point".to_owned(),
        ));
    }
    let mut arguments = None;
    let mut allocator = None;
    for (name, ty) in &main.params {
        let (slot, input) = match ty {
            Ty::Arguments => (&mut arguments, "argument list"),
            Ty::Allocator(_) => (&mut allocator, "allocator"),
            Ty::AppendFile(_) | Ty::AppendDir(_) | Ty::Capability(..) => continue,
            Ty::SelfRef(..) if crate::host::device(aliases, *ty).is_some() => continue,
            Ty::SelfRef(record, _) | Ty::Record(record) => {
                if let Some(device) = crate::host::device_name(aliases, *record) {
                    return Err(fail(format!(
                        "main parameter `{name}` must borrow the device as &mut {device}"
                    )));
                }
                return Err(fail(format!(
                    "main parameter `{name}` requests an application record. Only provider devices are available as record launch inputs"
                )));
            }
            Ty::Bytes => {
                return Err(fail(format!(
                    "main parameter `{name}` has type Bytes. Use &[Bytes] to receive command arguments"
                )));
            }
            _ => {
                return Err(fail(format!(
                    "main parameter `{name}` has unsupported launch type {}",
                    ty.name(aliases)
                )));
            }
        };
        if let Some(first) = slot.replace(name) {
            return Err(fail(format!(
                "main parameters `{first}` and `{name}` both request the single {input}"
            )));
        }
    }
    if !matches!(main.result, Ty::Int | Ty::Never | Ty::Unit) {
        return Err(fail(format!(
            "main must return Unit, Int or Never, found {}",
            main.result.name(aliases)
        )));
    }
    Ok(())
}
