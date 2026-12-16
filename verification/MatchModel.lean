import Occurrence
open Alunan.V2 Occurrence

namespace MatchModel

-- This model never computes the last candidate by subtraction.
def find (line pat : List Nat) : Bool :=
  (List.range (line.length + 1)).any fun j => pat.isPrefixOf (line.drop j)

theorem correct (line pat : List Nat) : find line pat = true ↔ contains line pat := by
  simp only [find, List.any_eq_true, List.mem_range, List.isPrefixOf_iff_prefix]
  constructor
  · rintro ⟨j, inRange, pref⟩
    have fits := pref.length_le
    rw [List.length_drop] at fits
    refine ⟨j, by omega, ?_⟩
    intro i hi
    rw [List.getElem?_eq_getElem hi, ← List.getElem?_drop]
    exact List.prefix_iff_getElem?.mp pref i hi
  · rintro ⟨j, fits, same⟩
    refine ⟨j, by omega, List.prefix_iff_getElem?.mpr ?_⟩
    intro i hi
    rw [List.getElem?_drop, same i hi, List.getElem?_eq_getElem hi]

def agreesWith (p : Program) (index : Nat) : Prop :=
  ∃ body, p.lookup index = some body ∧
    ∀ line pat, valid p line → valid p pat →
      returns p ⟨body.start index [.bytes line, .bytes pat], [], [], []⟩
        (.scalar .bool (if find line pat then 1 else 0)) []

theorem agreement {p index} (h : matcher p index) : agreesWith p index := by
  obtain ⟨_, _, body, lookup, _, _, run⟩ := h
  refine ⟨body, lookup, ?_⟩
  intro line pat hl hp
  obtain ⟨hit, spec, result⟩ := run line pat hl hp
  rwa [show find line pat = hit from Bool.eq_iff_iff.mpr ((correct line pat).trans spec.symm)]

end MatchModel
