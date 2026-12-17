import Std

namespace Mask

-- ADR 0900 assumes a disjoint key. Each store reads the original byte at its
-- own index. The coverage theorem rules out a prior store to that index.
abbrev Key := Fin 4 → UInt8
abbrev Data := Nat → UInt8
abbrev Store := Nat × UInt8

def bytewise (data : Data) (key : Key) (length : Nat) : List Store :=
  (List.range length).map fun i => (i, data i ^^^ key ⟨i % 4, by omega⟩)

-- The checked loop carries v5 across the back edge and resets it before the load.
def reset (offset : Nat) := if offset = 4 then 0 else offset

def offset : Nat → Nat
  | 0 => 0
  | i + 1 => reset (offset i) + 1

theorem checked_phase (i : Nat) :
    offset i ≤ 4 ∧ reset (offset i) = i % 4 := by
  induction i with
  | zero => decide
  | succ i ih =>
    rw [offset, ih.2]
    unfold reset
    split <;> omega

def checked (data : Data) (key : Key) (length : Nat) : List Store :=
  (List.range length).map fun i =>
    let phase : Fin 4 := ⟨reset (offset i), by rw [(checked_phase i).2]; omega⟩
    (i, data i ^^^ key phase)

theorem checked_bytewise (data : Data) (key : Key) (length : Nat) :
    checked data key length = bytewise data key length := by
  apply List.map_congr_left
  intro i _
  simp only [(checked_phase i).2]

def shuffle : List Nat := [0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 2, 3]

theorem shuffle_bounds : shuffle.length = 16 ∧
    ∀ lane : Fin 16, shuffle[lane.val] < 8 := by
  decide

-- Both inputs to vector.shuffle are the same four-byte key.
def shuffleIndex (lane : Fin 16) : Fin 8 :=
  ⟨shuffle[lane.val], shuffle_bounds.2 lane⟩

theorem shuffle_phase : ∀ lane : Fin 16, (shuffleIndex lane).val % 4 = lane.val % 4 := by
  decide

def vectorBlock (data : Data) (key : Key) (base : Nat) : List Store :=
  List.ofFn fun lane : Fin 16 =>
    let i := base + lane.val
    let phase : Fin 4 := ⟨(shuffleIndex lane).val % 4, by omega⟩
    (i, data i ^^^ key phase)

def vectorEnd (length : Nat) := length - length % 16

theorem split_length (length : Nat) :
    vectorEnd length = 16 * (length / 16) ∧
    vectorEnd length + length % 16 = length ∧ length % 16 < 16 := by
  unfold vectorEnd
  omega

theorem vector_bounds (length base lane : Nat) (aligned : base % 16 = 0)
    (more : base < vectorEnd length) (inBlock : lane < 16) :
    base + 16 ≤ vectorEnd length ∧ base + lane < length ∧
    (base + lane) % 4 = lane % 4 := by
  have := split_length length
  omega

theorem tail_bounds (length j : Nat) (more : j < length % 16) :
    j + 1 ≤ length % 16 ∧ vectorEnd length + j < length ∧
    (vectorEnd length + j) % 4 = j % 4 := by
  have := split_length length
  omega

def vectors (data : Data) (key : Key) (blocks : Nat) : List Store :=
  (List.range blocks).flatMap fun b => vectorBlock data key (16 * b)

def scalarTail (data : Data) (key : Key) (length : Nat) : List Store :=
  (List.range (length % 16)).map fun j =>
    let i := vectorEnd length + j
    (i, data i ^^^ key ⟨j % 4, by omega⟩)

def lowered (data : Data) (key : Key) (length : Nat) : List Store :=
  vectors data key (vectorEnd length / 16) ++ scalarTail data key length

theorem vectors_bytewise (data : Data) (key : Key) (blocks : Nat) :
    vectors data key blocks = bytewise data key (16 * blocks) := by
  induction blocks with
  | zero => rfl
  | succ b ih =>
    unfold vectors at ih ⊢
    rw [List.range_succ, List.flatMap_append, List.flatMap_singleton, ih, Nat.mul_succ]
    unfold bytewise
    rw [List.range_add, List.map_append, List.map_map]
    congr 1
    unfold vectorBlock
    apply List.ext_getElem (by simp)
    intro lane h₁ h₂
    simp only [List.getElem_ofFn, List.getElem_map, List.getElem_range,
      Function.comp_apply, shuffle_phase, show (16 * b + lane) % 4 = lane % 4 by omega]

theorem lowered_bytewise (data : Data) (key : Key) (length : Nat) :
    lowered data key length = bytewise data key length := by
  have split := split_length length
  unfold lowered
  rw [vectors_bytewise, show 16 * (vectorEnd length / 16) = vectorEnd length by omega]
  conv => rhs; rw [← split.2.1]
  unfold bytewise
  rw [List.range_add, List.map_append, List.map_map]
  congr 1
  apply List.map_congr_left
  intro j hj
  have phase := (tail_bounds length j (List.mem_range.mp hj)).2.2
  simp only [Function.comp_apply, phase]

theorem correspondence (data : Data) (key : Key) (length : Nat) :
    checked data key length = bytewise data key length ∧
    lowered data key length = bytewise data key length :=
  ⟨checked_bytewise data key length, lowered_bytewise data key length⟩

theorem coverage (data : Data) (key : Key) (length : Nat) :
    (checked data key length).map Prod.fst = List.range length ∧
    (lowered data key length).map Prod.fst = List.range length := by
  rw [checked_bytewise, lowered_bytewise]
  simp [bytewise, Function.comp_def]

def rotate (key : Key) (consumed : Nat) : Key :=
  fun i => key ⟨(consumed % 4 + i.val) % 4, by omega⟩

theorem split_call (data : Data) (key : Key) (first rest : Nat) :
    lowered data key first ++
      (lowered (fun j => data (first + j)) (rotate key first) rest).map
        (fun store => (first + store.1, store.2)) =
    checked data key (first + rest) := by
  rw [lowered_bytewise, lowered_bytewise, checked_bytewise]
  unfold bytewise
  rw [List.range_add, List.map_append, List.map_map, List.map_map]
  congr 1
  apply List.map_congr_left
  intro j _
  simp only [Function.comp_apply, rotate, Nat.add_mod_mod, Nat.mod_add_mod]

end Mask
