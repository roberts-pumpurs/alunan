import ReportSpec
import Subject
open Alunan.V3 Subject

theorem reportContract : Report.contract program := by
  intro line pattern hit reply hl hp
  have params : program.root.params = [.bytes, .bytes] := rfl
  cases hit <;> cases reply <;>
    simp [Program.run, checked, Program.entry, params, hl, hp, guard] <;> rfl
