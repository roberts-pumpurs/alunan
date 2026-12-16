//! Check the final Chip A ELF. Each ordinary call graph is acyclic after
//! tail transfers become jumps. Count every emitted frame once for each
//! context, even when the contexts share code. IRQ0 cannot preempt itself.
use object::{
    Object, ObjectSection, ObjectSegment, ObjectSymbol,
    read::{
        Bytes,
        elf::{ElfFile32, ProgramHeader},
    },
};
use std::{collections::BTreeSet, ops::Range, path::Path};

const FLASH: Range<u64> = 0x08000000..0x08020000;
const RAM: Range<u64> = 0x20000000..0x20008000;
const STACK: u64 = 8192;

fn reserve(regions: &mut Vec<Range<u64>>, region: Range<u64>) -> Result<(), String> {
    if regions
        .iter()
        .any(|r| r.start < region.end && region.start < r.end)
    {
        return Err(format!("overlapping Chip A loads at {:#x}", region.start));
    }
    regions.push(region);
    Ok(())
}

// The loader writes flash at p_paddr. Startup copies initialized data
// to p_vaddr and clears BSS, leaving the top of SRAM for the shared stack.
fn load_map(
    image: &ElfFile32<object::LittleEndian>,
    vectors: &[u8],
) -> Result<Vec<Range<u64>>, String> {
    let address = |name| {
        image
            .symbol_by_name(name)
            .map(|s| s.address())
            .ok_or_else(|| format!("missing Chip A startup symbol {name}"))
    };
    let data_range = address("_data_start")?..address("_data_end")?;
    let bss_range = address("_bss_start")?..address("_bss_end")?;
    let source = address("_data_load")?;
    let mut initialized = data_range.start == data_range.end;
    let mut cleared = bss_range.start == bss_range.end;
    let mut loads = vec![];
    let mut code = vec![];
    let mut reset = false;
    for segment in image.segments() {
        let start = segment.address();
        let end = start + segment.size();
        let load = u64::from(segment.elf_program_header().p_paddr(image.endian()));
        let data = segment.data().map_err(|e| e.to_string())?;
        let len = data.len() as u64;
        let flags = segment.permissions();
        if len > segment.size() || !flags.readable() {
            return Err(format!("invalid Chip A segment at {start:#x}"));
        }
        if len > 0 {
            if !FLASH.contains(&load) || load + len > FLASH.end {
                return Err(format!("Chip A load outside flash at {load:#x}"));
            }
            reserve(&mut loads, load..load + len)?;
        }
        if FLASH.contains(&start) {
            if load != start || len != segment.size() || flags.writable() {
                return Err(format!("invalid Chip A flash mapping at {start:#x}"));
            }
            if flags.executable() {
                code.push(start..end);
            }
            if start == FLASH.start && data.starts_with(vectors) {
                reset = true;
            }
        } else {
            if !RAM.contains(&start)
                || end > RAM.end - STACK
                || flags.executable()
                || !flags.writable()
            {
                return Err(format!("Chip A segment outside data RAM at {start:#x}"));
            }
            if len > 0 {
                if (start..start + len) != data_range || source != load {
                    return Err("Chip A data load disagrees with startup copy".into());
                }
                initialized = true;
            }
            if len < segment.size() {
                if (start + len..end) != bss_range {
                    return Err("Chip A BSS disagrees with startup clear".into());
                }
                cleared = true;
            }
            if segment.size() > 0 {
                reserve(&mut loads, start..end)?;
            }
        }
    }
    if !initialized || !cleared {
        return Err("missing Chip A startup RAM segment".into());
    }
    if !reset {
        return Err("Chip A reset vector is not loaded at the start of flash".into());
    }
    Ok(code)
}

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
    if image.architecture() != object::Architecture::Arm
        || image.kind() != object::ObjectKind::Executable
    {
        return Err("expected a Chip A ARM executable".into());
    }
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
    if image.section_by_name(".vectors").unwrap().address() != FLASH.start
        || word(0)? != RAM.end
        || word(4)? != image.entry()
        || image.entry() & 1 == 0
        || vectors.len() != if irq { 68 } else { 8 }
    {
        return Err("invalid Chip A reset vector or stack pointer".into());
    }
    let code = load_map(&image, vectors)?;
    let (addresses, bound) = frames(section(".stack_sizes")?, irq)?;
    let mut handler = None;
    let mut start = None;
    for symbol in image
        .symbols()
        .filter(|s| s.is_definition() && s.kind() == object::SymbolKind::Text)
    {
        let name = symbol.name().map_err(|e| e.to_string())?;
        // These are table references. Firmware never unwinds.
        if matches!(name, "__aeabi_unwind_cpp_pr0" | "__aeabi_unwind_cpp_pr1") {
            continue;
        }
        let pc = symbol.address() & !1;
        if !code
            .iter()
            .any(|r| r.contains(&pc) && pc + symbol.size() <= r.end)
        {
            return Err(format!("{name} is outside executable Chip A flash"));
        }
        if !addresses.contains(&pc) {
            return Err(format!("missing static stack size for {name}"));
        }
        if name == "_start" {
            start = Some(symbol.address());
        }
        if name == "irq0" {
            handler = Some(symbol.address());
        }
    }
    if start != Some(image.entry()) {
        return Err("Chip A reset must select the verified _start function".into());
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
