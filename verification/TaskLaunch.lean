import MachineRoot

open Alunan.V3 Subject
namespace TaskLaunch

inductive Decision where
  | start (task : Nat)
  | wait
  | done
  | missing (offset : Nat)
  deriving DecidableEq

def bytes (s : String) := s.toUTF8.data.toList.map UInt8.toNat

private def decode : Value → Option Decision
  | .ok (.error (.numbered name variants 0 index payload)) => do
    guard ((bytes "_Launch").isSuffixOf name && variants == ["Start", "Wait", "Done"].map bytes)
    match index, payload with
    | 0, some task => some (.start task)
    | 1, none => some .wait
    | 2, none => some .done
    | _, _ => none
  | .error (.located name variants problem problems offset 0) => do
    guard ((bytes "_GraphError").isSuffixOf name && variants == [bytes "At"])
    guard ((bytes "_Problem").isSuffixOf problem && problems.head? == some (bytes "Missing"))
    return .missing offset
  | _ => none

def observe (graph : String) (state : List Nat) : Option (Decision × List Nat) := do
  guard (program.root.params == [.bytes, .array])
  let (edges, .returned answer []) ← machine 4096 [.bytes (bytes graph), .bytes state] [] | none
  let root := (← edges.getLast?).before
  guard (root.active.function == 0 && root.callers.isEmpty)
  let .bytes final ← root.active.read 1 | none
  return (← decode answer, final)

end TaskLaunch
