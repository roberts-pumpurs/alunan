import Std

namespace StoreRecovery

inductive Op where
  | put (key value : List Nat)
  | delete (key : List Nat)
  deriving DecidableEq

inductive Stop where
  | «end» | incomplete | corrupt
  deriving DecidableEq

structure Trace where
  reads : List (Nat × List Op)
  stop : Stop
  recoverEnd : Nat
  recoverStop : Stop

-- ADR 0600. A tag and two lengths precede each operation's bytes.
def bodySize (ops : List Op) : Nat :=
  (ops.map fun
    | .put k v => 5 + k.length + v.length
    | .delete k => 5 + k.length).sum

def valid (ops : List Op) : Bool :=
  !ops.isEmpty && bodySize ops ≤ 65535 && ops.all fun
    | .put k v => k.all (· < 256) && v.all (· < 256)
    | .delete k => k.all (· < 256)

def frameSize (ops : List Op) := 7 + bodySize ops + 4 + 1

def bytes : List (List Op) → Nat
  | [] => 0
  | tx :: rest => frameSize tx + bytes rest

-- One writer appends in order. A crash leaves a byte prefix that contains
-- all acknowledged frames. The separate damage case has the full length
-- and a bad commit or checksum at the given index after the intact prefix.
def persists (history : List (List Op)) (ack size : Nat) (damage : Option Nat) : Bool :=
  history.all valid && ack ≤ history.length && bytes (history.take ack) ≤ size &&
    match damage with
    | none => size ≤ bytes history
    | some i => ack ≤ i && i < history.length && size == bytes history

-- Check one readTransaction and its ordered nextOperation results at a time.
-- 'left' counts frames before the first damaged frame or the end of the log.
def check (offset size left : Nat) (stop : Stop) (recoverEnd : Nat) :
    List (List Op) → List (Nat × List Op) → Bool
  | [], reads => reads.isEmpty && decide (recoverEnd = offset ∧ offset = size ∧ stop = .end)
  | tx :: _, [] =>
    recoverEnd == offset &&
      if left = 0 then decide (stop = .corrupt)
      else if offset = size then decide (stop = .end)
      else decide (size < offset + frameSize tx ∧ stop = .incomplete)
  | tx :: rest, (next, ops) :: reads =>
    left > 0 && next == offset + frameSize tx && next ≤ size && decide (ops = tx) &&
      check next size (left - 1) stop recoverEnd rest reads

def accepts (history : List (List Op)) (ack size : Nat) (damage : Option Nat)
    (observed : Trace) : Bool :=
  persists history ack size damage && decide (observed.stop = observed.recoverStop) &&
    check 0 size (damage.getD history.length) observed.stop observed.recoverEnd history observed.reads

def boundaries (offset : Nat) : List (List Op) → List (Nat × List Op)
  | [] => []
  | tx :: rest =>
    let next := offset + frameSize tx
    (next, tx) :: boundaries next rest

theorem transitions {history : List (List Op)} {reads : List (Nat × List Op)}
    {offset size left recoverEnd : Nat} {stop : Stop} (start : offset ≤ size)
    (ok : check offset size left stop recoverEnd history reads = true) :
    let n := reads.length
    n ≤ history.length ∧ n ≤ left ∧
    reads = boundaries offset (history.take n) ∧
    recoverEnd = offset + bytes (history.take n) ∧ recoverEnd ≤ size ∧
    stop = (if n = left ∧ n < history.length then .corrupt
            else if recoverEnd = size then .end else .incomplete) ∧
    ∀ i, i ≤ history.length → i ≤ left → offset + bytes (history.take i) ≤ size → i ≤ n := by
  induction history generalizing reads offset left with
  | nil =>
    cases reads <;> simp [check, boundaries, bytes] at ok ⊢
    grind
  | cons tx rest ih =>
    cases reads with
    | nil =>
      simp [check, boundaries, bytes] at ok ⊢
      obtain ⟨rfl, terminal⟩ := ok
      refine ⟨rfl, start, ?_, ?_⟩
      · grind
      · intro i hi hl fits
        cases i with
        | zero => rfl
        | succ i =>
          simp [bytes] at fits
          simp [frameSize] at fits terminal
          grind
    | cons read reads =>
      obtain ⟨next, ops⟩ := read
      simp only [check, Bool.and_eq_true, decide_eq_true_eq, beq_iff_eq] at ok
      obtain ⟨⟨⟨⟨pos, rfl⟩, fits⟩, rfl⟩, tail⟩ := ok
      obtain ⟨len, intact, steps, last, bound, terminal, longest⟩ := ih fits tail
      simp only [List.length_cons, List.take_succ_cons, boundaries, bytes, List.cons.injEq,
        true_and, Nat.succ_lt_succ_iff]
      refine ⟨by omega, by omega, steps, by omega, bound, ?_, ?_⟩
      · simp only [show reads.length + 1 = left ↔ reads.length = left - 1 by omega]
        exact terminal
      · intro i hi hl enough
        cases i with
        | zero => omega
        | succ i =>
          simp [bytes] at enough
          exact Nat.succ_le_succ (longest i (by omega) (by omega) (by omega))

private theorem bytes_mono (history : List (List Op)) {i j : Nat} (le : i ≤ j) :
    bytes (history.take i) ≤ bytes (history.take j) := by
  induction history generalizing i j with
  | nil => simp
  | cons tx rest ih =>
    cases i with
    | zero => simp [bytes]
    | succ i =>
      cases j with
      | zero => omega
      | succ j => simp [bytes, ih (Nat.le_of_succ_le_succ le)]

private theorem payloads (offset : Nat) (txs : List (List Op)) :
    (boundaries offset txs).map Prod.snd = txs := by
  induction txs generalizing offset <;> simp_all [boundaries]

variable {history : List (List Op)} {ack size : Nat} {damage : Option Nat} {observed : Trace}

theorem atomicRecovery (ok : accepts history ack size damage observed = true) :
    let n := observed.reads.length
    ack ≤ n ∧ n ≤ history.length ∧
    observed.reads = boundaries 0 (history.take n) ∧
    observed.reads.map Prod.snd = history.take n ∧
    observed.recoverEnd = bytes (history.take n) ∧
    observed.recoverStop = observed.stop ∧
    (∀ i, i ≤ history.length → (i ≤ n ↔
      bytes (history.take i) ≤ size ∧ i ≤ damage.getD history.length)) ∧
    match damage with
    | none => observed.stop = if observed.recoverEnd = size then .end else .incomplete
    | some i => n = i ∧ observed.stop = .corrupt := by
  simp only [accepts, persists, Bool.and_eq_true, decide_eq_true_eq] at ok
  obtain ⟨⟨⟨⟨⟨_, ackLen⟩, ackFits⟩, mode⟩, stops⟩, checked⟩ := ok
  obtain ⟨len, intact, reads, last, bound, stop, longest⟩ := transitions (Nat.zero_le size) checked
  simp only [Nat.zero_add] at last longest
  have ackIntact : ack ≤ damage.getD history.length := by
    cases damage with
    | none => exact ackLen
    | some i =>
      simp only [Bool.and_eq_true, decide_eq_true_eq] at mode
      exact mode.1.1
  refine ⟨longest ack ackLen ackIntact ackFits, len, reads, ?_, last, stops.symm, ?_, ?_⟩
  · exact (congrArg (List.map Prod.snd) reads).trans (payloads _ _)
  · intro i hi
    constructor
    · intro before
      exact ⟨Nat.le_trans (bytes_mono history before) (last ▸ bound), Nat.le_trans before intact⟩
    · exact fun ⟨fits, valid⟩ => longest i hi valid fits
  · cases damage with
    | none =>
      simp only [Option.getD_none] at stop
      grind
    | some i =>
      simp only [Bool.and_eq_true, decide_eq_true_eq, beq_iff_eq] at mode
      obtain ⟨⟨_, lt⟩, rfl⟩ := mode
      have fits := bytes_mono history (Nat.le_of_lt lt)
      rw [List.take_length] at fits
      have eq := Nat.le_antisymm intact (longest i (Nat.le_of_lt lt) (by simp) fits)
      simpa [eq, lt] using stop

theorem acknowledgedPrefix (ok : accepts history ack size damage observed = true) :
    (observed.reads.map Prod.snd).take ack = history.take ack := by
  obtain ⟨covered, _, _, ops, _⟩ := atomicRecovery ok
  rw [ops, List.take_take, Nat.min_eq_left covered]

end StoreRecovery
