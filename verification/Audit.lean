import Lean

open Lean Elab Command

-- Resolve the exact declaration after importing the proof into a fresh environment.
elab "#audit_proof " id:ident : command => do
  let name := id.getId
  let some (.thmInfo decl) := (← getEnv).find? name
    | throwError "expected a theorem named {name}"
  let used ← collectAxioms name
  for ax in used do
    unless #[``propext, ``Classical.choice, ``Quot.sound].contains ax do
      throwError "{name} depends on forbidden axiom {ax}"
  logInfo m!"{name} : {decl.type}\n  axioms {used.toList}"
