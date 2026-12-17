//! Produce a proof project from the same graph as dump-lean. No source
//! identifiers or user-supplied tactic text enter the generated proof.
use super::{Map, Project, Tools, runner};
use crate::{
    adr_0058_tooling_defaults::Checked,
    adr_0102_lean,
    compiler::Program,
    data::{Binary, Body, Exit, Op, Ty},
};
use std::fmt::Write;

// An acyclic invocation can visit each instruction and exit at most once.
// Charge callees once per call site. Lean checks the witness by execution.
fn fuel(program: &Program, index: usize, seen: &mut Map<usize, Option<usize>>) -> Option<usize> {
    if let Some(result) = seen.get(&index) {
        return *result;
    }
    seen.insert(index, None);
    let body = &program.bodies[index];
    if !body.repeated_blocks().is_empty() {
        return None;
    }
    let mut total = body
        .blocks
        .values()
        .map(|b| b.instructions.len() + 1)
        .sum::<usize>();
    for (callee, _) in body.callees() {
        total = total.checked_add(fuel(program, callee, seen)?)?;
    }
    seen.insert(index, Some(total));
    Some(total)
}

fn scalar(ty: Ty, word: &str) -> Option<(&'static str, &str)> {
    Some(match ty {
        Ty::Bool => ("bool", "2"),
        Ty::U8 => ("u8", "256"),
        Ty::U32 => ("u32", "2^32"),
        Ty::U64 => ("u64", "2^64"),
        Ty::Usize => ("usize", word),
        _ => return None,
    })
}

// Try a single loop with an increasing word. Its guard, progress and
// return still have to reduce in Lean. Keep arbitrary values in every
// other temporary so the induction cannot depend on the first iteration.
fn counted(
    body: &Body,
    export: &adr_0102_lean::Export,
    params: &[String],
    bits: u32,
) -> Option<String> {
    let start = &body.blocks[body.entry];
    let Exit::Jump(header) = start.exit else {
        return None;
    };
    let head = &body.blocks[header];
    let Exit::Branch { yes, no, .. } = head.exit else {
        return None;
    };
    let first = &body.blocks[yes];
    let mut search = String::new();
    let step = if let Exit::Branch { yes, no, .. } = first.exit {
        let hit = &body.blocks[yes];
        if !matches!(hit.exit, Exit::Return(_))
            || !first
                .instructions
                .iter()
                .any(|i| matches!(i.op, Op::Index(..)))
        {
            return None;
        }
        search = format!(
            include_str!("search.lean"),
            test = first.instructions.len() + 1,
            hit = hit.instructions.len() + 1
        );
        &body.blocks[no]
    } else {
        first
    };
    let exit = &body.blocks[no];
    if step.exit != Exit::Jump(header) || !matches!(exit.exit, Exit::Return(_)) {
        return None;
    }
    let counter = step.instructions.iter().find_map(|inst| match inst.op {
        Op::Binary(Binary::Add, x, _) if inst.dest == x && body.locals[x].0 == Ty::Usize => Some(x),
        _ => None,
    })?;
    // A value initialized before the loop and reassigned in it must
    // remain in range at every entry, including the first one.
    let mut carried = Map::new();
    for inst in [head, first, step]
        .into_iter()
        .flat_map(|b| &b.instructions)
    {
        let x = inst.dest;
        let slot = *export.root_slots.get(x)?;
        if x != counter && (slot < params.len() || start.instructions.iter().any(|i| i.dest == x)) {
            carried.insert(slot, body.locals[x].0);
        }
    }
    let mut invariant = String::new();
    let mut intro = String::new();
    let word = format!("2^{bits}");
    let index = *export.root_slots.get(counter)?;
    let mut other = Vec::new();
    let mut slots = Vec::new();
    for slot in 0..export.root_slots.iter().count() {
        slots.push(if slot == index {
            "some (.scalar .usize i)".to_owned()
        } else if let Some(&ty) = carried.get(&slot) {
            let (tag, limit) = scalar(ty, &word)?;
            write!(invariant, "∀ k{slot} : Nat, k{slot} < {limit} → ").unwrap();
            write!(intro, " k{slot} valid{slot}").unwrap();
            format!("some (.scalar .{tag} k{slot})")
        } else if let Some(value) = params.get(slot) {
            format!("some ({value})")
        } else {
            other.push(format!("s{slot}"));
            format!("s{slot}")
        });
    }
    Some(format!(
        include_str!("counted.lean"),
        bits = bits,
        slots = slots.join(", "),
        other = other.join(" "),
        invariant = invariant,
        search = search,
        intro = intro,
        args = params.join(", "),
        start = start.instructions.len() + 1,
        head = head.instructions.len() + 1,
        body = step.instructions.len() + 1,
        exit = exit.instructions.len() + 1
    ))
}

fn generate(
    program: &Program,
    index: usize,
    export: &adr_0102_lean::Export,
) -> Result<String, String> {
    let sig = &program.signatures[index];
    if !sig.needs.is_empty() {
        return Err("automatic totality requires a closed function without effects".into());
    }
    let mut params = String::new();
    let mut intro = String::new();
    let mut bounds = String::new();
    let mut args = Vec::new();
    let mut lists = Vec::new();
    let bits = crate::adr_0069_compilation_targets::current().bits;
    for (i, (_, ty)) in sig.params.iter().enumerate() {
        let (tag, limit) = match ty {
            Ty::Unit => {
                args.push(".scalar .unit 0".into());
                continue;
            }
            Ty::Bytes => {
                write!(
                    params,
                    "∀ (x{i} : List Nat), x{i}.length < 2^p.bits → x{i}.all (· < 256) = true → "
                )
                .unwrap();
                write!(intro, " x{i} h{i} bytes{i}").unwrap();
                write!(bounds, ", h{i}, bytes{i}").unwrap();
                args.push(format!(".bytes x{i}"));
                lists.push(i);
                continue;
            }
            _ => scalar(*ty, "2^p.bits").ok_or_else(|| {
                format!("automatic totality does not support parameter {}", i + 1)
            })?,
        };
        write!(params, "∀ (x{i} : Nat), x{i} < {limit} → ").unwrap();
        write!(intro, " x{i} h{i}").unwrap();
        write!(bounds, ", h{i}").unwrap();
        args.push(format!(".scalar .{tag} x{i}"));
    }
    let steps = fuel(program, index, &mut Map::new());
    let induction = if steps.is_none() {
        counted(&program.bodies[index], export, &args, bits)
    } else {
        None
    };
    let lemmas = if induction.is_some() {
        include_str!("induction.lean")
    } else {
        ""
    };
    let args = args.join(", ");
    let mut source = format!(
        r#"import Subject
open Alunan.V3 Subject
namespace Obligations

def returns (p : Program) : Prop :=
  {params}∃ fuel, (match p.run fuel [{args}] with
    | some (.returned v []) => v.valid p.bits p.root.result
    | _ => false) = true

{lemmas}
attribute [local cbv_opaque] Nat.ble Nat.beq Nat.sub Nat.add Nat.mul List.length
attribute [local cbv_eval] List.length_cons List.length_nil
set_option linter.unusedSimpArgs false in
theorem total : returns program := by
  unfold returns
"#
    );
    if !intro.is_empty() {
        writeln!(source, "  intro{intro}").unwrap();
    }
    writeln!(
        source,
        r#"  have width : program.bits = {bits} := rfl
  simp only [width] at *
  have entry : program.entry [{args}] [] =
      some ⟨program.root.start 0 [{args}], [], [], []⟩ := by
    simp [Program.entry, program, Value.valid, Ty.limit, guard{bounds}] <;> rfl
  simp [Program.run, checked, entry, guard]"#
    )
    .unwrap();
    if let Some(loop_proof) = induction {
        source.push_str(&loop_proof);
        return Ok(source);
    }
    let Some(steps) = steps else {
        source.push_str("  -- Supply an invariant and a decreasing measure for the repeated path.\nend Obligations\n");
        return Ok(source);
    };
    writeln!(source, "  refine ⟨{steps}, ?_⟩").unwrap();
    for i in lists {
        writeln!(source, "  all_goals cases x{i} <;> simp only [List.all_nil, List.all_cons, Bool.and_eq_true, decide_eq_true_eq] at bytes{i}").unwrap();
    }
    source.push_str(include_str!("discharge.lean"));
    Ok(source)
}

pub fn prove(unit: &Checked, item: &str) -> Result<(), String> {
    let index = adr_0102_lean::locate(&unit.program, &unit.sources, item)?;
    let export = adr_0102_lean::extract(&unit.program, &unit.sources, item, &[])?;
    let source = generate(&unit.program, index, &export)?;
    crate::adr_0058_tooling_defaults::output(&source)?;
    let project = Project {
        files: Map::from([("Obligations.lean".into(), source)]),
        libraries: Default::default(),
    };
    let tools = Tools::load()?;
    match runner::prove(
        "Obligations.returns",
        "Obligations.total",
        &project,
        &tools,
        &export.render(),
        false,
    ) {
        Ok(audit) => {
            eprintln!(
                "proved {} for {item}, axioms [{}]",
                audit.theorem,
                audit.axioms.join(", ")
            );
            Ok(())
        }
        Err(runner::Failure::Open(message)) => {
            let site = crate::diagnostic::Error::new(
                unit.program.signatures[index].span.clone(),
                format!("open obligation for {item}"),
            )
            .render_files(&unit.sources);
            Err(format!("{site}\n{}\n{message}", export.map))
        }
        Err(runner::Failure::Error(message)) => Err(message),
    }
}
