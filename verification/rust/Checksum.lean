import AlunanBridge.Funs
open alunan_bridge
open Aeneas Aeneas.Std Result

def checksum (bytes : List U8) : Nat := (bytes.map (·.val)).sum % 2^32

def rest (xs : List U8) (i : Nat) (sum : Nat) :=
  (sum + ((xs.drop i).map (·.val)).sum) % 2^32

theorem advance {xs : List U8} {i : Nat} (h : i < xs.length) (sum : Nat) :
    rest xs (i+1) ((sum + xs[i].val) % 2^32) = rest xs i sum := by
  unfold rest
  rw [List.drop_eq_getElem_cons h, List.map_cons, List.sum_cons, Nat.mod_add_mod, Nat.add_assoc]

theorem complete {xs : List U8} {i : Nat} (h : xs.length ≤ i) (sum : U32) :
    sum.val = rest xs i sum.val := by
  unfold rest
  rw [List.drop_eq_nil_of_le h]
  simp

theorem hash_loop_spec (bytes : Slice U8) (sum : U32) (i : Usize) :
    byte_sum.sum.hash_loop bytes sum i ⦃ r => r.val = rest bytes.val i.val sum.val ⦄ := by
  unfold byte_sum.sum.hash_loop
  simp
  split
  · step
    simp [lift]
    rename_i h

    have inc : (i.wrapping_add 1#usize).val = i.val + 1 := by
      rw [Usize.wrapping_add_val_eq, Nat.mod_eq_of_lt]
      · simp
      · have hb := bytes.length_ineq
        simp [Usize.size, Usize.numBits]
        simp [Usize.max, Usize.numBits] at hb
        omega
    have same := advance h sum.val
    rw [← same, ← inc]
    subst i2
    have combined (x : U8) : (core.num.U32.wrapping_add sum (core.convert.num.FromU32U8.from x)).val =
        (sum.val + x.val) % 2^32 := by simp [U32.size, U32.numBits]
    rw [← combined (bytes.val[i.val])]
    exact hash_loop_spec _ _ _
  · simp
    apply complete
    scalar_tac
termination_by bytes.length - i.val
decreasing_by simp only [inc, Slice.length]; omega

theorem hash_spec (bytes : Slice U8) :
    byte_sum.sum.hash bytes ⦃ r => r.val = checksum bytes.val ⦄ := by
  simpa [rest, checksum] using hash_loop_spec bytes 0#u32 0#usize

#print axioms hash_spec
