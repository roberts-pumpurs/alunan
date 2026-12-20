use super::*;
use crate::adr_0069_compilation_targets::Backend;
use std::{fmt::Write, path::Path, process::Command};

pub(super) fn startup(program: &Program, entry: usize, mlir: bool) -> Result<String, String> {
    if !crate::host::native(program) {
        return Err("thumbv6m-none-eabi requires an admitted board startup and link layout".into());
    }
    let mut ir = String::from(include_str!("thumb.ll"));
    let peak = frames::peak(program, entry, |p, i, called| {
        frames::frame(&p.bodies[i]).saturating_add(called)
    });
    if peak != 0 {
        writeln!(
            ir,
            "@arrays = global [{peak} x i8] zeroinitializer, align 8"
        )
        .unwrap();
        writeln!(ir, "@next_frame = global ptr @arrays").unwrap();
    }

    let mut vectors = vec!["ptr @_stack_top", "ptr @_start"];
    for i in crate::host::reachable(program, entry) {
        if crate::host::line(&program.signatures[i], &program.aliases.visibility) {
            let linkage = if mlir { "" } else { "internal " };
            writeln!(
                ir,
                "@f{i} = {linkage}alias void (ptr, ptr, ptr, ptr, ptr, ptr, ptr), ptr @withLine"
            )
            .unwrap();
            vectors.resize(16, "ptr null");
            vectors.push("ptr @irq0");
        }
    }
    writeln!(
        ir,
        "@vectors = constant [{} x ptr] [{}], section \".vectors\"",
        vectors.len(),
        vectors.join(", ")
    )
    .unwrap();

    let sig = &program.signatures[entry];
    let mut args = String::from("ptr %out");
    let mut command = String::from("define internal void @chip_command(ptr %out) {\n");
    for (i, (_, ty)) in sig.params.iter().enumerate() {
        // Each admitted device has a single field. SensorPort starts with lost = false.
        crate::host::device(&program.aliases, *ty).ok_or("expected a Chip A device")?;
        writeln!(
            command,
            "  %state{i} = alloca i64, align 8\n  store i64 0, ptr %state{i}\n  %device{i} = alloca i64, align 8\n  %address{i} = ptrtoint ptr %state{i} to i64\n  store i64 %address{i}, ptr %device{i}"
        )
        .unwrap();
        write!(args, ", ptr %device{i}").unwrap();
    }
    for id in services(sig) {
        let interface = &program.interfaces[id];
        let name = crate::host::name(&interface.name);
        let mut operations = Vec::new();
        for method in &interface.operations {
            let adapter = Backend::Thumb.adapter(name, &method.name)?;
            operations.push(format!("%ChipOperation {{ i64 0, ptr @{adapter}, i32 0 }}"));
        }
        writeln!(
            ir,
            "@chip_service{id} = internal constant [{} x %ChipOperation] [{}], align 8",
            operations.len(),
            operations.join(", ")
        )
        .unwrap();
        write!(args, ", ptr @chip_service{id}").unwrap();
    }
    writeln!(command, "  call void @f{entry}({args})").unwrap();
    command.push_str(match sig.result {
        Ty::Never => "  unreachable\n",
        Ty::Unit => "  store i64 0, ptr %out\n  ret void\n",
        Ty::Int => "  ret void\n",
        _ => unreachable!("checked command result"),
    });
    writeln!(ir, "{command}}}").unwrap();
    Ok(ir)
}

pub(super) fn link(obj: &Path, exe: &Path, trace: bool) -> Result<(), String> {
    use object::{Object, ObjectSection, read::elf::ElfFile32};

    // Derive the expected vector layout from the input, before the linker runs.
    let bytes = std::fs::read(obj).map_err(|e| e.to_string())?;
    let image = ElfFile32::<object::LittleEndian>::parse(&*bytes).map_err(|e| e.to_string())?;
    let irq = image
        .section_by_name(".vectors")
        .ok_or("missing .vectors")?
        .size()
        > 8;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let layout = dir.path().join("chip_a.ld");
    std::fs::write(
        &layout,
        include_str!("../../adr_0071_host_environments/chip_a.ld"),
    )
    .map_err(|e| e.to_string())?;
    let mut link = Command::new("zig");
    link.args(["ld.lld", "--gc-sections", "-z", "max-page-size=4", "-T"])
        .arg(layout)
        .arg(obj)
        .arg("-o")
        .arg(exe);
    if trace {
        eprintln!("{link:?}");
    }
    let status = link
        .status()
        .map_err(|e| format!("cannot start zig ld.lld: {e}"))?;
    if !status.success() {
        return Err(format!("zig ld.lld failed with {status}"));
    }
    crate::adr_0078_interrupts::verify(exe, irq, trace)
}
