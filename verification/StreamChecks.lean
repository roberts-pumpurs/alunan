import StreamSpec
open Alunan.V3

namespace StreamChecks

set_option maxHeartbeats 2000000

theorem allSplits (i : Fin 5) :
    observe (success (i.val + 1)) = some (hit, success (i.val + 1)) := by
  revert i
  decide +kernel

theorem firstFailure :
    observe (refusal 1) = some (.error .memory, refusal 1) := by decide +kernel

theorem replacementFailure :
    observe (refusal 2) = some (.error .memory, refusal 2) := by decide +kernel

-- A failed read must not flush the pending suffix as EOF would.
theorem readFailure :
    let events : List Event := [.input 8192 (.bytes [97]), .growth 1 true none,
      .input 8192 (.error .Cancelled), .cleanup (some ⟨1, 1, [97]⟩)]
    observe events = some (.error (.read .Cancelled), events) := by decide +kernel

theorem writeFailure :
    let events : List Event := [.input 8192 (.bytes [97]), .growth 1 true none,
      .input 8192 (.bytes []), .output [97] (some .BrokenPipe), .cleanup (some ⟨1, 1, [97]⟩)]
    observe events = some (.error (.write .BrokenPipe), events) := by decide +kernel

end StreamChecks
