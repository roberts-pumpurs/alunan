import Specification
import Subject
open Alunan.V3 Subject

theorem Version.rejectLongVersion : Specification.rejectLongVersion program := by
  intro a b c d rest valid
  have params : program.root.params = [.bytes] := rfl
  simp [Program.run, checked, Program.entry, params, valid, guard]
  rfl
