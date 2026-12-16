import InstalledRoot
open Alunan.V2 Subject

private def request (line : List Nat) :=
  Event.request ("Output.line".toList.map Char.toNat) [.bytes line]

theorem emptyPattern (line : List Nat)
    (hl : (Value.bytes line).valid program.bits .bytes = true) :
    program.run 48 [.bytes line, .bytes [], .scalar .bool 1] =
      some (.returned (.error (.write .BrokenPipe)) [request line]) := by
  have params : program.root.params = [.bytes, .bytes, .bool] := rfl
  simp [Program.run, checked, Program.entry, params, hl, guard]
  cbv

theorem suffixFailure :
    program.run 256 [.bytes [97,98,99], .bytes [98,99], .scalar .bool 1] =
      some (.returned (.error (.write .BrokenPipe)) [request [97,98,99]]) := by decide +kernel

theorem suffixSuccess :
    program.run 256 [.bytes [97,98,99], .bytes [98,99], .scalar .bool 0] =
      some (.returned (.ok (.scalar .bool 1)) [request [97,98,99]]) := by decide +kernel

theorem miss :
    program.run 256 [.bytes [97,98,99], .bytes [100], .scalar .bool 1] =
      some (.returned (.ok (.scalar .bool 0)) []) := by decide +kernel

theorem matchingHead (x : Nat) (tail : List Nat)
    (hl : (Value.bytes (x :: tail)).valid program.bits .bytes = true)
    (hp : (Value.bytes [x]).valid program.bits .bytes = true) :
    program.run 80 [.bytes (x::tail), .bytes [x], .scalar .bool 1] =
      some (.returned (.error (.write .BrokenPipe)) [request (x::tail)]) := by
  have params : program.root.params = [.bytes, .bytes, .bool] := rfl
  simp [Program.run, checked, Program.entry, params, hl, hp, guard]
  cbv
