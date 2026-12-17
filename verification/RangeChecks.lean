import Alunan
open Alunan.V3

theorem restoreRange_contents (parent bytes : List Nat) (a b : Nat)
    (size : a + bytes.length = b) (inside : b ≤ parent.length) :
    let result := restoreRange parent bytes a b
    result.length = parent.length ∧ result.take a = parent.take a ∧
    (result.drop a).take (b - a) = bytes ∧ result.drop b = parent.drop b := by
  have prefixSize : (parent.take a).length = a := by
    simp only [List.length_take]
    omega
  have endSize : (parent.take a ++ bytes).length = b := by
    rw [List.length_append, prefixSize, size]
  dsimp only [restoreRange]
  refine ⟨?_, ?_, ?_, ?_⟩
  · rw [List.length_append, endSize, List.length_drop]
    omega
  · rw [List.append_assoc]
    simpa only [prefixSize] using
      List.take_append_length (l₁ := parent.take a) (l₂ := bytes ++ parent.drop b)
  · have drop := List.drop_append_length (l₁ := parent.take a) (l₂ := bytes ++ parent.drop b)
    rw [prefixSize] at drop
    rw [List.append_assoc, drop, show b - a = bytes.length by omega, List.take_append_length]
  · simpa only [endSize] using
      List.drop_append_length (l₁ := parent.take a ++ bytes) (l₂ := parent.drop b)
