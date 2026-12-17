import MachineRoot
open Alunan.V3 Subject Subject.MachineView

namespace ReadChecks

private def site (short : Bool) : Site :=
  ⟨1, if short then 1 else 2, 3, "Input.read".toUTF8.data.toList.map UInt8.toNat, 2⟩

private def events (short : Bool) : List Event :=
  [.request (site short) [.bytes (if short then [7] else [7, 7])],
   .reply (site short) (if short then .error (.read .Cancelled) else .ok (.scalar .usize 1))]

private def run (short : Bool) := machine 64 [.scalar .bool (if short then 1 else 0)] []

theorem observed (short : Bool) :
    (run short).map Prod.snd = some (.returned (.scalar .u8 81) (events short)) := by
  cases short <;> decide +kernel

theorem acceptsCount (bytes : List Nat) (first past n : Nat)
    (size : first + bytes.length = past) :
    readReplyFits bytes (.ok (.scalar .usize n)) = true ↔ n ≤ past - first := by
  simp only [readReplyFits, decide_eq_true_eq]
  omega

theorem countFits (short : Bool) (value : Value) (origin : Site) (bytes : List Nat) (n : Nat)
    (success : (run short).map Prod.snd = some (.returned value
      [.request origin [.bytes bytes], .reply origin (.ok (.scalar .usize n))])) :
    n ≤ bytes.length := by
  rw [observed] at success
  cases short <;> simp [events] at success
  obtain ⟨_, ⟨_, rfl⟩, _, rfl⟩ := success
  decide

-- Check the caller immediately after the reply, before any subsequent store.
private def parents (short : Bool) :=
  ((run short).map Prod.fst).getD [] |>.filterMap fun edge =>
    match edge.events, edge.after with
    | [.reply _ _], .running m => m.active.read 1
    | _, _ => none

theorem restored (short : Bool) :
    parents short = [.bytes [7, 81, 7, 7]] := by
  cases short <;> decide +kernel

end ReadChecks
