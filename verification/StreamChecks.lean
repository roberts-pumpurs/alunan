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
    observe cancelled = some (.error (.read .Cancelled), cancelled) := by decide +kernel

theorem writeFailure :
    observe brokenPipe = some (.error (.write .BrokenPipe), brokenPipe) := by decide +kernel

end StreamChecks
