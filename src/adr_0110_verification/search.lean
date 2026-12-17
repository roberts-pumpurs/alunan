apply resume {test}
cbv
{update}rw [byteAt?, List.getElem?_eq_getElem (by (try simp only [Nat.sub_eq]); omega)]
cbv
cases test : Nat.beq _ _ <;> cbv
case true =>
{hit}
