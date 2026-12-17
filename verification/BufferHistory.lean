-- tests/buffer_history.py appends this file to Alunan.lean to unfold private operations.
namespace Alunan.V3.BufferHistory

variable {p : Program} {m n : Machine} {x z dest y a : Nat} {b c : Buffer} {xs : List Nat}

def Here (p : Program) (m : Machine) (dest : Nat) (op : Op) : Prop :=
  ∃ d block, p.lookup m.active.function = some d ∧
    d.blocks[m.active.block]? = some block ∧ block.code[m.active.offset]? = some ⟨dest, op⟩

def nextFrame (m : Machine) : Frame := {m.active with offset := m.active.offset + 1}

def write (m : Machine) (x dest : Nat) (b : Buffer) (result : Value) : Machine :=
  {m with active := ((nextFrame m).store x (.buffer b)).store dest result}

def freed (m : Machine) (x dest : Nat) (b : Buffer) : Machine :=
  {m with active := ({nextFrame m with slots := m.active.slots.set x none}).store dest (.scalar .unit 0)
          trace := m.trace ++ [.cleanup b.live]}

theorem clearStep (site : Here p m dest (.clear x)) (buf : m.active.read x = some (.buffer b)) :
    step p m = .running (write m x dest {b with bytes := []} (.scalar .unit 0)) := by
  obtain ⟨d, block, fn, bb, op⟩ := site
  simp [step, advance, fn, bb, op, buf, Transition.apply, write, nextFrame]

theorem freeStep (site : Here p m dest (.free x a)) (alloc : m.active.read a = some .allocator)
    (buf : m.active.read x = some (.buffer b)) :
    step p m = .running (freed m x dest b) := by
  obtain ⟨d, block, fn, bb, op⟩ := site
  simp [step, advance, fn, bb, op, alloc, buf, Transition.apply, freed, nextFrame]
  cases m.answers with
  | nil => rfl
  | cons h _ => cases h <;> rfl

def attempt : Event → Bool
  | .growth .. => true
  | _ => false

def fresh (trace : List Event) := 1 + trace.countP attempt

def success := Value.ok (.scalar .unit 0)

def failed (m : Machine) (dest : Nat) : Machine :=
  {m with active := (nextFrame m).store dest (.error .memory)}

theorem growStep (site : Here p m dest (.grow x y a)) (alloc : m.active.read a = some .allocator)
    (buf : m.active.read x = some (.buffer b)) (data : m.active.read y = some (.bytes xs)) :
    let required := b.bytes.length + xs.length
    let size := max required (min (2^p.bits - 1) (2 * b.capacity))
    step p m =
      if required ≥ 2^p.bits then .running (failed m dest)
      else if required ≤ b.capacity then
        .running (write m x dest {b with bytes := b.bytes ++ xs} success)
      else match m.answers with
        | .host (.allocate false) :: rest =>
          .running {failed m dest with answers := rest, trace := m.trace ++ [.growth size false none]}
        | .host (.allocate true) :: rest =>
          .running {write m x dest ⟨fresh m.trace, size, b.bytes ++ xs⟩ success with
                    answers := rest, trace := m.trace ++ [.growth size true b.live]}
        | _ => .stuck m.trace := by
  obtain ⟨d, block, fn, bb, op⟩ := site
  unfold Frame.read at alloc buf data
  simp [step, advance, fn, bb, op, growBuffer, Frame.read, alloc, buf, data]
  by_cases overflow : 2^p.bits ≤ b.bytes.length + xs.length
  · simp [overflow]; rfl
  by_cases fits : b.bytes.length + xs.length ≤ b.capacity
  · simp [overflow, fits]; rfl
  simp [overflow, fits]
  cases m.answers with
  | nil => rfl
  | cons h rest =>
    cases h with
    | host reply =>
      cases reply with
      | allocate ok => cases ok <;> rfl
      | _ => rfl
    | _ => rfl

-- Index zero represents the initial empty buffer. Refusals take an index too.
def outcomes (trace : List Event) : List Bool :=
  false :: (trace.filter attempt).map fun e => match e with
    | .growth _ ok _ => ok
    | _ => false

def acquired (trace : List Event) (i : Nat) : Nat :=
  if (outcomes trace)[i]? = some true then 1 else 0

def release : Event → Option Nat
  | .growth _ _ old | .cleanup old => old.map Buffer.request
  | _ => none

def releases (trace : List Event) (i : Nat) := (trace.filterMap release).count i

def owes (b : Buffer) (i : Nat) := ((b.live.map Buffer.request).toList).count i

def Balanced (trace : List Event) (b c : Buffer) : Prop :=
  ∀ i, releases trace i + owes b i + owes c i = acquired trace i

theorem nextIndex (trace : List Event) : (outcomes trace).length = fresh trace := by
  simp [outcomes, fresh, List.countP_eq_length_filter, Nat.add_comm]

theorem freshRequest {trace : List Event} (inv : Balanced trace b c) :
    releases trace (fresh trace) + owes b (fresh trace) + owes c (fresh trace) = 0 := by
  rw [inv]
  simp [acquired, List.getElem?_eq_none (Nat.le_of_eq (nextIndex trace))]

theorem onGrowth (trace : List Event) (size : Nat) (ok : Bool) (old : Option Buffer) (i : Nat) :
    acquired (trace ++ [.growth size ok old]) i =
    acquired trace i + (if i = fresh trace ∧ ok then 1 else 0) := by
  have append : outcomes (trace ++ [.growth size ok old]) = outcomes trace ++ [ok] := by
    simp [outcomes, List.filter_cons, attempt]
  unfold acquired
  rw [append, List.getElem?_append, nextIndex]
  split
  · rw [ite_eq_right (by omega : ¬ (i = fresh trace ∧ ok = true)), Nat.add_zero]
  · rw [List.getElem?_eq_none (by rw [nextIndex]; omega : (outcomes trace).length ≤ i)]
    by_cases h : i = fresh trace
    · simp [h]
    · rw [List.getElem?_eq_none (by simp; omega : [ok].length ≤ i - fresh trace)]
      simp [h]

theorem refused {trace : List Event} (inv : Balanced trace b c) (size : Nat) :
    Balanced (trace ++ [.growth size false none]) b c := by
  intro i
  simpa [onGrowth, releases, List.filterMap_cons, release] using inv i

theorem replaced {trace : List Event} (inv : Balanced trace b c) (size : Nat) (pos : 0 < size) :
    Balanced (trace ++ [.growth size true b.live]) ⟨fresh trace, size, xs⟩ c := by
  intro i
  have old := inv i
  have delta : releases (trace ++ [.growth size true b.live]) i = releases trace i + owes b i := by
    unfold releases owes
    cases b.live <;> simp [List.filterMap_cons, release]
  rw [onGrowth, delta]
  have new : owes ⟨fresh trace, size, xs⟩ i = if i = fresh trace ∧ true = true then 1 else 0 := by
    simp [owes, Buffer.live, Nat.ne_of_gt pos, List.count_cons, eq_comm (a := fresh trace)]
  rw [new]
  omega

theorem bytesChanged {trace : List Event} (inv : Balanced trace b c) (bytes : List Nat) :
    Balanced trace {b with bytes} c := by
  intro i
  have same : owes {b with bytes} i = owes b i := by
    simp [owes, Buffer.live]
    split <;> rfl
  rw [same]
  exact inv i

structure Slots (m : Machine) (x z dest : Nat) : Prop where
  separate : x ≠ z
  target : x < m.active.slots.length
  result : dest < m.active.slots.length
  first : dest ≠ x
  second : dest ≠ z

def Owns (m : Machine) (x z : Nat) (c : Buffer) : Prop :=
  ∃ b, m.active.read x = some (.buffer b) ∧ m.active.read z = some (.buffer c) ∧
    Balanced m.trace b c

theorem written (s : Slots m x z dest) (other : m.active.read z = some (.buffer c))
    {trace : List Event} (inv : Balanced trace b c) (result : Value) (answers : List Answer) :
    Owns {write m x dest b result with trace, answers} x z c := by
  refine ⟨b, ?_, ?_, inv⟩
  · simp [write, nextFrame, Frame.read, Frame.store, List.getElem?_set_ne s.first,
      List.getElem?_set_self s.target]
  · simpa [write, nextFrame, Frame.read, Frame.store, List.getElem?_set_ne s.second,
      List.getElem?_set_ne s.separate] using other

theorem unchanged (s : Slots m x z dest) (buf : m.active.read x = some (.buffer b))
    (other : m.active.read z = some (.buffer c)) {trace : List Event} (inv : Balanced trace b c)
    (answers : List Answer) :
    Owns {failed m dest with trace, answers} x z c := by
  refine ⟨b, ?_, ?_, inv⟩
  · simpa [failed, nextFrame, Frame.read, Frame.store, List.getElem?_set_ne s.first] using buf
  · simpa [failed, nextFrame, Frame.read, Frame.store, List.getElem?_set_ne s.second] using other

-- Intervening machine steps may load new bytes or branch, but must preserve
-- the two owners and the trace. No assumption about the result of grow or clear.
inductive History (p : Program) (x z : Nat) (start : Machine) : Machine → Prop where
  | start : History p x z start start
  | grow {m n : Machine} {dest y a : Nat} {xs : List Nat} (prev : History p x z start m)
      (site : Here p m dest (.grow x y a)) (s : Slots m x z dest)
      (alloc : m.active.read a = some .allocator) (data : m.active.read y = some (.bytes xs))
      (run : step p m = .running n) : History p x z start n
  | clear {m n : Machine} {dest : Nat} (prev : History p x z start m)
      (site : Here p m dest (.clear x)) (s : Slots m x z dest)
      (run : step p m = .running n) : History p x z start n
  | frame {m n : Machine} (prev : History p x z start m) (run : step p m = .running n)
      (first : n.active.read x = m.active.read x) (second : n.active.read z = m.active.read z)
      (same : n.trace = m.trace) : History p x z start n

theorem preserve (path : History p x z m n) (initial : Owns m x z c) : Owns n x z c := by
  induction path with
  | start => exact initial
  | frame _ _ first second same ih =>
    unfold Owns
    rw [first, second, same]
    exact ih
  | clear _ site s run ih =>
    obtain ⟨b, buf, other, inv⟩ := ih
    rw [clearStep site buf, State.running.injEq] at run
    subst_vars
    exact written s other (bytesChanged inv []) _ _
  | grow _ site s alloc data run ih =>
    obtain ⟨b, buf, other, inv⟩ := ih
    rw [growStep site alloc buf data] at run
    split at run
    · cases run
      exact unchanged s buf other inv _
    split at run
    · cases run
      exact written s other (bytesChanged inv _) _ _
    split at run
    · cases run
      exact unchanged s buf other (refused inv _) _
    · cases run
      exact written s other (replaced inv _ (by omega)) _ _
    · contradiction

theorem empty (first : m.active.read x = some (.buffer ⟨0, 0, []⟩))
    (second : m.active.read z = some (.buffer ⟨0, 0, []⟩)) (start : m.trace = []) :
    Owns m x z ⟨0, 0, []⟩ := by
  refine ⟨_, first, second, ?_⟩
  rw [start]
  intro i
  cases i <;> simp [owes, Buffer.live, releases, acquired, outcomes]

-- Either owner can be selected for the next history or the first free.
theorem swap (inv : Owns m x z c) : ∃ b, Owns m z x b := by
  obtain ⟨b, buf, other, balance⟩ := inv
  refine ⟨b, c, other, buf, fun i => ?_⟩
  rw [← balance i, Nat.add_right_comm]

theorem paid (trace : List Event) (b : Buffer) (i : Nat) :
    releases (trace ++ [.cleanup b.live]) i = releases trace i + owes b i ∧
    acquired (trace ++ [.cleanup b.live]) i = acquired trace i := by
  unfold releases owes acquired outcomes
  cases b.live <;> simp [List.filterMap_cons, release, attempt]

theorem cleanup {start mid : Machine} {target other dest' a' : Nat}
    (path : History p target other start m) (initial : Owns start target other c)
    (order : (x = target ∧ z = other) ∨ (x = other ∧ z = target))
    (first : Here p m dest (.free x a)) (s : Slots m x z dest)
    (alloc : m.active.read a = some .allocator) (run : step p m = .running mid)
    (second : Here p mid dest' (.free z a')) (t : Slots mid z x dest')
    (alloc' : mid.active.read a' = some .allocator) (run' : step p mid = .running n) :
    n.active.read x = none ∧ n.active.read z = none ∧
    ∀ i, releases n.trace i = acquired n.trace i := by
  have owned : ∃ held, Owns m x z held := by
    rcases order with ⟨rfl, rfl⟩ | ⟨rfl, rfl⟩
    · exact ⟨c, preserve path initial⟩
    · exact swap (preserve path initial)
  obtain ⟨held, b, buf, keptOther, balance⟩ := owned
  rw [freeStep first alloc buf] at run
  cases run
  have kept : (freed m x dest b).active.read z = some (.buffer held) := by
    simpa [freed, Frame.read, Frame.store, List.getElem?_set_ne s.second,
      List.getElem?_set_ne s.separate] using keptOther
  rw [freeStep second alloc' kept] at run'
  cases run'
  refine ⟨?_, ?_, fun i => ?_⟩
  · simp [freed, Frame.read, Frame.store, List.getElem?_set_ne t.second,
      List.getElem?_set_ne t.separate, List.getElem?_set_ne s.first, List.getElem?_set_self s.target]
  · change ((freed m x dest b).active.slots.set z none |>.set dest' _)[z]?.join = none
    rw [List.getElem?_set_ne t.first, List.getElem?_set_self t.target]
    rfl
  · simp only [freed]
    rw [(paid _ held i).1, (paid _ held i).2, (paid _ b i).1, (paid _ b i).2, balance]

end Alunan.V3.BufferHistory
