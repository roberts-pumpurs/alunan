//! Produce a proof project from the same graph as dump-lean. No source
//! identifiers or user-supplied tactic text enter the generated proof.
use super::{Map, Project, Tools, runner};
use crate::{adr_0058_tooling_defaults::Checked, adr_0102_lean, compiler::Program, data::Ty};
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

mod counted;
mod cursor;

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
    let word = "2^p.bits";
    for (i, (_, ty)) in sig.params.iter().enumerate() {
        let (arg, limit) = match ty {
            Ty::Unit => {
                args.push(".scalar .unit 0".into());
                continue;
            }
            Ty::Bytes => {
                write!(
                    params,
                    "∀ (x{i} : List Nat), x{i}.length < {word} → x{i}.all (· < 256) = true → "
                )
                .unwrap();
                write!(intro, " x{i} h{i} bytes{i}").unwrap();
                write!(bounds, ", h{i}, bytes{i}").unwrap();
                args.push(format!(".bytes x{i}"));
                lists.push(i);
                continue;
            }
            Ty::SelfRef(record, Some(_))
                if let [field] = program.aliases.records.get(*record).fields.as_slice()
                    && field.ty == Ty::Usize =>
            {
                (format!(".cell x{i}"), word)
            }
            _ => {
                let (tag, limit) = scalar(*ty, word).ok_or_else(|| {
                    format!("automatic totality does not support parameter {}", i + 1)
                })?;
                (format!(".scalar .{tag} x{i}"), limit)
            }
        };
        write!(params, "∀ (x{i} : Nat), x{i} < {limit} → ").unwrap();
        write!(intro, " x{i} h{i}").unwrap();
        write!(bounds, ", h{i}").unwrap();
        args.push(arg);
    }
    let (lemmas, proof) = if let Some(steps) = fuel(program, index, &mut Map::new()) {
        let mut proof = format!("  refine ⟨{steps}, ?_⟩\n");
        for i in lists {
            writeln!(proof, "  all_goals cases x{i} <;> simp only [List.all_nil, List.all_cons, Bool.and_eq_true, decide_eq_true_eq] at bytes{i}").unwrap();
        }
        proof.push_str(include_str!("discharge.lean"));
        (
            include_str!("obligations/branch_bool.lean").to_owned(),
            proof,
        )
    } else if let Some(proof) = counted::prove(program, export, &args, bits) {
        (include_str!("induction.lean").to_owned(), proof)
    } else if let Some(lemmas) = cursor::prove(program, index) {
        (
            lemmas,
            "  exact ⟨scanFuel, (boundedScan x0).2⟩\nend Obligations\n".into(),
        )
    } else {
        (String::new(), "  -- Supply an invariant and a decreasing measure for the repeated path.\nend Obligations\n".into())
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
    have validCell (n bits : Nat) : (Value.cell n).valid bits .cell = decide (n < 2^bits) := rfl
    simp [Program.entry, program, ↓validCell, Value.valid, Ty.limit, guard{bounds}] <;> rfl
  simp [Program.run, checked, entry, guard]"#
    )
    .unwrap();
    source.push_str(&proof);
    Ok(source)
}

pub fn prove(unit: &Checked, item: &str) -> Result<(), String> {
    let export = adr_0102_lean::extract(&unit.program, &unit.sources, item, &[])?;
    let index = export.layouts[0].function;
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
