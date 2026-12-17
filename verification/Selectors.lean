import MachineRoot
import Occurrence

open Alunan.V3 Subject Subject.MachineView
namespace Selectors

private def line := "Output.line".toList.map Char.toNat

-- The two installed instances of report have different handlers.
def broken := select program 1 line
def sink := select program 2 line

theorem coverage :
    broken = some (Occurrence.site true) ∧ sink = some (Occurrence.site false) ∧
    candidates program line = [Occurrence.site true, Occurrence.site false] := by decide +kernel

end Selectors
