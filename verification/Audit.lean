import Lean

open Lean Elab Command

-- Resolve the exact declaration after importing the proof into a fresh environment.
private def audit (name : Name) : CommandElabM (String × Array String) := do
  let some (.thmInfo decl) := (← getEnv).find? name
    | throwError "expected a theorem named {name}"
  let used ← collectAxioms name
  for ax in used do
    unless #[``propext, ``Classical.choice, ``Quot.sound].contains ax do
      throwError "{name} depends on forbidden axiom {ax}"
  let statement ← liftTermElabM <| Meta.ppExpr decl.type
  return (statement.pretty, used.map (·.toString))

elab "#audit_proof " id:ident : command => do
  let (statement, axioms) ← audit id.getId
  logInfo m!"{id.getId} : {statement}\n  axioms {axioms.toList}"

elab "#record_proof " id:ident : command => do
  let (statement, axioms) ← audit id.getId
  let record := Json.mkObj [("theorem", toJson id.getId.toString),
    ("statement", toJson statement), ("axioms", toJson axioms)]
  IO.FS.writeFile "audit.json" record.compress
