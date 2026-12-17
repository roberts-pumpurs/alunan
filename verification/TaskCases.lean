import MachineRoot

open Alunan.V3 Subject
namespace TaskCases

-- All five markers at lengths zero through two, then a mixed queue before
-- and after cancellation. The last byte is outside the marker set.
def states : List (List Nat) :=
  let markers := [0, 1, 2, 3, 4]
  [[]] ++ markers.map (fun x => [x]) ++
    markers.flatMap (fun x => markers.map (fun y => [x, y])) ++
    [[0, 1, 2, 3, 4, 0, 255], [4, 1, 2, 3, 4, 4, 255]]

-- The runner resolves definition 1 to State.marker in schedule.alu.
theorem callsMarker : program.assumptions = [] ∧
    ((program.root.blocks.flatMap Block.code).any fun i =>
      i.op matches .call (.body 1) _) = true := by decide +kernel

-- The return step discards the root frame. Read its exclusive parameter
-- immediately before that step, and require a completed, event-free run.
def observe (args : List Value) : Option (Value × List Nat) := do
  guard (program.root.params.head? == some .array)
  let (edges, .returned answer []) ← machine 512 args [] | none
  let root := (← edges.getLast?).before
  guard (root.active.function == 0 && root.callers.isEmpty)
  let .bytes final ← root.active.read 0 | none
  return (answer, final)

def encode (result : Option (Value × List Nat)) : Option (List Nat) := do
  let (.scalar _ answer, final) ← result | none
  return answer :: final

def cancel (state : List Nat) := observe [.bytes state]

private def nameBytes (s : String) := s.toUTF8.data.toList.map UInt8.toNat

def finish (state : List Nat) (task outcome : Nat) : Option (Value × List Nat) := do
  let [.array, .usize, .tag name variants] := program.root.params | none
  guard ((nameBytes "_Outcome").isSuffixOf name && variants == ["Succeeded", "Failed"].map nameBytes)
  observe [.bytes state, .scalar .usize task, .scalar (.tag name variants) outcome]

end TaskCases
