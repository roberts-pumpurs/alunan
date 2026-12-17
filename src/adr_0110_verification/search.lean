      apply resume {test}
      cbv
      rw [byteAt?, List.getElem?_eq_getElem (by omega)]
      cbv
      cases test : Nat.beq _ _ <;> cbv
      case true =>
        apply resume {hit}
        cbv
        apply finish
        cbv <;> (rw [Nat.ble_eq] <;> omega)
