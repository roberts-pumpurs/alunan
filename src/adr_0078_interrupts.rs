//! Check the final Chip A ELF. Each ordinary call graph is acyclic after
//! tail transfers become jumps. Count every emitted frame once for each
//! context, even when the contexts share code. IRQ0 cannot preempt itself.
use object::{
    Object, ObjectSection, ObjectSymbol,
    read::{Bytes, elf::ElfFile32},
};
use std::{collections::BTreeSet, path::Path};

const STACK: u64 = 8192;
fn frames(data: &[u8], irq: bool) -> Result<(BTreeSet<u64>, u64), String> {
    let mut bytes = Bytes(data);
    let mut addresses = BTreeSet::new();
    let mut total = 0u64;
    while !bytes.0.is_empty() {
        let address = bytes
            .read::<[u8; 4]>()
            .map_err(|_| "missing stack address")?;
        addresses.insert(u32::from_le_bytes(*address) as u64);
        let size = bytes.read_uleb128().map_err(|_| "missing stack size")?;
        total = total.saturating_add(size);
    }
    // Eight hardware-saved words plus one possible alignment word.
    let bound = if irq {
        total.saturating_mul(2).saturating_add(36)
    } else {
        total
    };
    if bound > STACK {
        return Err(format!("Chip A stack bound {bound} exceeds {STACK} bytes"));
    }
    Ok((addresses, bound))
}

pub fn verify(path: &Path, irq: bool, trace: bool) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let image = ElfFile32::<object::LittleEndian>::parse(&*bytes).map_err(|e| e.to_string())?;
    let section = |name| {
        image
            .section_by_name(name)
            .ok_or_else(|| format!("missing {name}"))?
            .data()
            .map_err(|e| e.to_string())
    };
    let vectors = section(".vectors")?;
    let word = |offset| -> Result<u64, String> {
        let data = vectors
            .get(offset..offset + 4)
            .ok_or("missing Chip A vector")?;
        Ok(u32::from_le_bytes(data.try_into().unwrap()) as u64)
    };
    if image.section_by_name(".vectors").unwrap().address() != 0x08000000
        || word(0)? != 0x20008000
        || word(4)? != image.entry()
        || image.entry() & 1 == 0
        || vectors.len() != if irq { 68 } else { 8 }
    {
        return Err("invalid Chip A reset vector or stack pointer".into());
    }
    let (addresses, bound) = frames(section(".stack_sizes")?, irq)?;
    let mut handler = None;
    for symbol in image
        .symbols()
        .filter(|s| s.is_definition() && s.kind() == object::SymbolKind::Text)
    {
        let name = symbol.name().map_err(|e| e.to_string())?;
        // These are table references. Firmware never unwinds.
        if matches!(name, "__aeabi_unwind_cpp_pr0" | "__aeabi_unwind_cpp_pr1") {
            continue;
        }
        if !addresses.contains(&(symbol.address() & !1)) {
            return Err(format!("missing static stack size for {name}"));
        }
        if name == "irq0" {
            handler = Some(symbol.address());
        }
    }
    if irq && (Some(word(64)?) != handler || word(64)? & 1 == 0) {
        return Err("IRQ0 does not select the admitted Thumb handler".into());
    }
    if trace {
        eprintln!("Chip A verified stack bound {bound}/{STACK} bytes, IRQ0 {irq}");
    }
    Ok(())
}

#[test]
fn irq_stack_includes_exception_frame_and_foreground() {
    // One 4096-byte function fits in isolation. Two contexts need 8228.
    let frame = [0, 0, 0, 8, 0x80, 0x20];
    assert_eq!(frames(&frame, false).unwrap().1, 4096);
    assert!(frames(&frame, true).unwrap_err().contains("8228"));
    assert!(frames(&frame[..5], true).is_err());
}
