import MachineRoot

open Alunan.V3 Subject Subject.MachineView
namespace ArrayChecks

private def writes := ((machine 64 [.scalar .usize 1, .scalar .u8 91] []).map Prod.fst).getD []
  |>.filterMap fun edge => do
    let frame := edge.before.active
    let body ← program.lookup frame.function
    let block ← body.blocks[frame.block]?
    let .storeByte dst _ _ := (← block.code[frame.offset]?).op | none
    let .running next := edge.after | none
    return (← frame.read dst, ← next.active.read dst)

theorem changes : writes = [
    (.bytes [7, 7, 7], .bytes [7, 91, 7]),
    (.bytes [7, 91, 7], .bytes [7, 45, 7])] := by decide +kernel

theorem independent :
    (machine 64 [.scalar .usize 1, .scalar .u8 91] []).map Prod.snd =
      some (.returned (.scalar .u8 91) []) := by decide +kernel

end ArrayChecks
