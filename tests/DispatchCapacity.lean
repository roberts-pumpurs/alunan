import Scheduler

open Admission Scheduler
namespace DispatchCapacity

def a : Slot := (0, 0)
def b : Slot := (1, 0)
def c : Slot := (2, 0)
def d : Slot := (3, 0)

def count (slot : Slot) (action : Action) (old : Nat) : Event := .count ⟨action, slot, old⟩

-- A is awaiting retirement, B is live, C is setting up, D lost the last slot.
def full : List Event := [
  count a .observe 3, count b .observe 3, count a .reserve 3,
  .start a 10 5, count b (.retry 3) 2, count b (.retry 2) 2,
  count b .reserve 2, .start b 11 6, count c .observe 1, count d .observe 1,
  count c .reserve 1, count d (.retry 1) 0, .done a 10 5, .free a 10]

def drain : List Event := [
  count c .rollback 0, count a (.retire 10) 1,
  count a .observe 2, count a .reserve 2, .start a 12 5,
  .done b 11 6, .free b 11, count b (.retire 11) 1,
  .done a 12 5, .free a 12, count a (.retire 12) 2]

theorem saturated : Steps requiredAtomics 3 (full ++ drain) 3 := by
  apply Steps.ofOrder
  · exact fun slot => ⟨.idle, everySlot (by decide +kernel) slot⟩
  · decide +kernel

example : ∃ s, Admission.replay ⟨3, [], []⟩ (full.filterMap Event.change) = some s ∧
    s.free = 0 ∧ s.held.length = 3 ∧ Agreement full s := by
  obtain ⟨s, run, valid, agree, _, result⟩ := saturated.capacity rfl (by decide)
  have zero : requiredAtomics.counter (↑(3 : Nat)) (full.filterMap Event.change) = some 0 := by
    decide +kernel
  rw [zero] at result
  have := Option.some.inj result
  exact ⟨s, run, by omega, by have := valid.1; omega, agree⟩

def counter (limit : Nat) (xs : List Event) :=
  requiredAtomics.counter limit (xs.filterMap Event.change)

-- A correct sum cannot distinguish a stale expectation or a stale admission.
example : let xs := [count a .observe 1, count a (.retry 2) 1, count a .reserve 1,
                      count a .rollback 0]
          counter 1 xs = some 1 ∧ phaseAt xs a = none := by decide +kernel

example : let xs := full ++ drain.dropLast ++ [count a (.retire 10) 2]
          counter 3 xs = some 3 ∧ phaseAt xs a = none := by decide +kernel

-- The old count agrees at both additions. The second return has no owner.
example : let xs := [count a .observe 1, count a .reserve 1, count a .rollback 0,
                      count a .rollback 1]
          counter 1 xs = some 2 ∧ phaseAt xs a = none := by decide +kernel

example : let xs := [count a .observe 0, count a .reserve 0]
          counter 0 xs = some (-1) ∧ phaseAt xs a = none := by decide +kernel

-- Freeing the mapping does not permit reuse until the fetch-add.
example : let xs := full ++ [count c .rollback 0, count a .observe 1, count a .reserve 1]
          counter 3 xs = some 0 ∧ phaseAt xs a = none := by decide +kernel

-- Two locally valid successes cannot both see the last slot.
example : let xs := [count a .observe 1, count b .observe 1, count a .reserve 1, count b .reserve 1]
          phaseAt xs a = some .reserved ∧ phaseAt xs b = some .reserved ∧
          counter 1 xs = none := by decide +kernel

end DispatchCapacity
