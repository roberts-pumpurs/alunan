import Lean

open Lean Elab Command

-- Resolve the exact declaration after importing the proof into a fresh environment.
private def checkedAxioms (name : Name) : CommandElabM (Array String) := do
  let used ← collectAxioms name
  for ax in used do
    unless #[``propext, ``Classical.choice, ``Quot.sound].contains ax do
      throwError "{name} depends on forbidden axiom {ax}"
  return (used.map (·.toString)).qsort (· < ·)

private def audit (name : Name) : CommandElabM (String × Array String) := do
  let some (.thmInfo decl) := (← getEnv).find? name
    | throwError "expected a theorem named {name}"
  let used ← checkedAxioms name
  let statement ← liftTermElabM <| Meta.ppExpr decl.type
  return (statement.pretty, used)

elab "#audit_proof " id:ident : command => do
  let (statement, axioms) ← audit id.getId
  logInfo m!"{id.getId} : {statement}\n  axioms {axioms.toList}"

private def origin (env : Environment) (name : Name) : String :=
  match env.getModuleIdxFor? name with
  | some i => env.header.moduleNames[i.toNat]!.toString
  | none => ""

-- A declaration's namespace need not match the module that defines it.
private def dependencies (roots : Array Name) (modules : Array String) :
    CommandElabM (Array Json) := do
  let env ← getEnv
  let mut seen : NameSet := {}
  let mut todo := roots
  let mut result := #[]
  while let some name := todo.back? do
    todo := todo.pop
    if seen.contains name then continue
    seen := seen.insert name
    let mod := origin env name
    unless modules.contains mod do continue
    let some info := env.find? name | throwError "missing declaration {name}"
    let kind := match info with
      | .thmInfo _ => "theorem"
      | .inductInfo _ => "inductive"
      | .ctorInfo _ => "constructor"
      | .recInfo _ => "recursor"
      | _ => "definition"
    let signature := info.type.getUsedConstants
    let body := match info.value? (allowOpaque := true) with
      | some value => value.getUsedConstants
      | none => match info with
        | .inductInfo val => val.ctors.toArray
        | .recInfo val => val.all.toArray
        | _ => #[]
    todo := todo ++ signature ++ body
    let refs := fun (names : Array Name) => toJson (names.map fun n => (n.toString, origin env n))
    let statement ← liftTermElabM <| Meta.ppExpr info.type
    result := result.push (Json.mkObj [
      ("name", toJson name.toString), ("module", toJson mod), ("kind", toJson kind),
      ("statement", toJson statement.pretty), ("signature", refs signature),
      ("body", refs body), ("axioms", toJson (← checkedAxioms name))])
  return result

elab "#record_proof " id:ident spec:ident mods:str* : command => do
  let (statement, axioms) ← audit id.getId
  let _ ← checkedAxioms spec.getId
  let decls ← dependencies #[id.getId, spec.getId] (mods.map (·.getString))
  let record := Json.mkObj [("theorem", toJson id.getId.toString),
    ("statement", toJson statement), ("axioms", toJson axioms),
    ("declarations", toJson decls)]
  IO.FS.writeFile "audit.json" record.compress
