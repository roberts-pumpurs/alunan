import MachineRoot
import SplitSpec
open Alunan.V3 Subject Subject.MachineView

namespace SplitChecks

def agreesAt (cut : Nat) (cancel : Bool) : Prop :=
  (machine 640 [.scalar .usize cut, .scalar .bool (if cancel then 1 else 0)] []).map Prod.snd =
    some (SplitSpec.expected cut cancel)

theorem allSplits (cut : Fin 6) (cancel : Bool) : agreesAt cut.val cancel := by
  unfold agreesAt
  simp only [machine_agrees]
  revert cut cancel
  decide +kernel

-- Cancellation changes the destination even though it returns no count.
theorem cancelledWrite :
    (((machine 640 [.scalar .usize 2, .scalar .bool 1] []).map Prod.fst).getD []).filterMap
      (fun e => match e.events, e.after with
        | [.reply _ (.error (.read .Cancelled))], .running m => m.active.read 5
        | _, _ => none) = [.bytes [33, 10, 100, 0, 0]] := by decide +kernel

end SplitChecks
