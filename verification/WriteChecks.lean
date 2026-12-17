import MachineRoot
open Alunan.V3 Subject

namespace WriteChecks

private def input : List Nat := [97, 98, 99, 100]
private def suffix : List Nat := [99, 100]

-- Keep both visits to the same installed operation and the raw host answers.
private def agrees (second : WriteReply) (answer result : Value) : Bool := Id.run do
  let [site] := MachineView.candidates program ("Output.write".toUTF8.data.toList.map UInt8.toNat)
    | return false
  let entry := program.hostEntry [.bytes input] [.writePrefix (.count 2), .writePrefix second]
  let some (_, .returned value events) := MachineView.extract program 96 entry
    | return false
  return decide (value = result ∧ events = [
    .request site [.bytes input], .writePrefix input (.count 2), .reply site (.ok (.scalar .usize 2)),
    .request site [.bytes suffix], .writePrefix suffix second, .reply site answer])

theorem brokenPipe :
    agrees (.error .BrokenPipe) (.error (.write .BrokenPipe)) (.error (.uncertain 2 .BrokenPipe)) =
      true := by decide +kernel

theorem zero :
    agrees (.count 0) (.ok (.scalar .usize 0)) (.error (.writeZero 2)) = true := by decide +kernel

theorem success :
    agrees (.count 2) (.ok (.scalar .usize 2)) (.ok (.scalar .unit 0)) = true := by decide +kernel

theorem oversized :
    agrees (.count 3) (.error (.write .BindingError)) (.error (.uncertain 2 .BindingError)) =
      true := by decide +kernel

end WriteChecks
