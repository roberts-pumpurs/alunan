import MatcherTarget
import MatchModel
open Alunan.V2 Subject

namespace Matcher

-- Blocks 3 and 6 are the outer and inner guards. Only slots 0, 1, 7 and
-- 14 survive across inner iterations. Block 4 initializes slot 14.
abbrev Scratch := Nat → Option Value
abbrev Stack := List (Frame × Nat)
def size (n : Nat) := some (Value.scalar .usize n)

def atLoop (line pat : List Nat) (stack : Stack) (block start i : Nat) (t : Scratch) : State :=
  .running ⟨⟨index, block, 0,
    [some (.bytes line), some (.bytes pat), t 2, t 3, t 4, t 5, t 6, size start,
     t 8, t 9, t 10, t 11, t 12, t 13, (if block == 3 then t 14 else size i), t 15, t 16, t 17, t 18, t 19,
     t 20, t 21, t 22, t 23, t 24, t 25, t 26, t 27, t 28, t 29, t 30, t 31]⟩, stack, [], []⟩

-- Use the actual post-step slots as witnesses for the arbitrary temporaries.
def recover : State → Scratch
  | .running m => fun n => m.active.read n
  | _ => fun _ => none

def start (line pat : List Nat) (k : Stack) : State :=
  .running ⟨body.start index [.bytes line, .bytes pat], k, [], []⟩

def done (k : Stack) (hit : Bool) : State :=
  let v := Value.scalar .bool (if hit then 1 else 0)
  match k with
  | [] => .returned v []
  | (f, dst) :: rest =>
    .running ⟨{f with slots := f.slots.set dst (some v)}, rest, [], []⟩

variable (line pat : List Nat) (k : Stack) (s i : Nat) (t : Scratch)

-- Reduce the printed blocks. Leave comparisons on symbolic lengths for
-- the hypotheses of each lemma. Step counts include the block exits.
section
attribute [local cbv_opaque] Nat.ble Nat.beq List.length
attribute [local cbv_eval] List.length_cons List.length_nil

theorem inspectByte (h : i < pat.length) :
    ∃ t', explore program 4 (atLoop line pat k 6 s i t) = atLoop line pat k 7 s i t' := by
  refine ⟨recover (explore program 4 (atLoop line pat k 6 s i t)), ?_⟩
  cbv
  have b : Nat.ble i.succ pat.length = true := decide_eq_true h
  rw [b]
  rfl

theorem advanceByte (h : i + 1 < 2 ^ program.bits) :
    ∃ t', explore program 3 (atLoop line pat k 9 s i t) = atLoop line pat k 6 s (i + 1) t' := by
  refine ⟨recover (explore program 3 (atLoop line pat k 9 s i t)), ?_⟩
  cbv
  conv at h => rhs; cbv
  rw [ite_eq_left h]
  cbv

section
attribute [local cbv_opaque] Nat.add byteAt?

theorem compareBytes (h : s.add i < 2 ^ program.bits) (x y : Nat)
    (hx : line[s + i]? = some x) (hy : pat[i]? = some y) :
    ∃ t', explore program 8 (atLoop line pat k 7 s i t) =
       atLoop line pat k (if x = y then 9 else 8) s i t' := by
  refine ⟨recover (explore program 8 (atLoop line pat k 7 s i t)), ?_⟩
  cbv
  conv at h => rhs; cbv
  rw [ite_eq_left h]
  cbv
  rw [show byteAt? line (s.add i) = some x from hx]
  cbv
  rw [show byteAt? pat i = some y from hy]
  cbv
  by_cases he : x = y
  · rw [show x.beq y = true from beq_iff_eq.mpr he, ite_eq_left he]
    rfl
  · rw [show x.beq y = false from beq_eq_false_iff_ne.mpr he, ite_eq_right he]
    rfl
end

theorem full (t : Scratch) :
    explore program 10 (atLoop line pat k 6 s pat.length t) = done k true := by
  cbv
  rw [show pat.length.succ.ble pat.length = false from decide_eq_false (Nat.lt_irrefl _)]
  cbv

theorem initial (h : pat.length ≤ line.length) :
    ∃ t', explore program 7 (start line pat k) = atLoop line pat k 3 0 0 t' := by
  refine ⟨recover (explore program 7 (start line pat k)), ?_⟩
  cbv
  rw [show line.length.succ.ble pat.length = false from decide_eq_false (Nat.not_lt.mpr h)]
  cbv

theorem tooLong (h : line.length < pat.length) :
    explore program 6 (start line pat k) = done k false := by
  cbv
  rw [show line.length.succ.ble pat.length = true from decide_eq_true h]
  cbv

theorem mismatch (h : i < pat.length) (bounded : s + 1 < 2 ^ program.bits) :
    ∃ t', explore program 7 (atLoop line pat k 8 s i t) = atLoop line pat k 3 (s + 1) 0 t' := by
  refine ⟨recover (explore program 7 (atLoop line pat k 8 s i t)), ?_⟩
  cbv
  rw [show i.beq pat.length = false from beq_eq_false_iff_ne.mpr (Nat.ne_of_lt h)]
  cbv
  conv at bounded => rhs; cbv
  rw [ite_eq_left bounded]
  cbv

attribute [local cbv_opaque] Nat.sub

theorem candidate (h : pat.length ≤ line.length) (fits : s ≤ line.length - pat.length) :
    ∃ t', explore program 9 (atLoop line pat k 3 s 0 t) = atLoop line pat k 6 s 0 t' := by
  refine ⟨recover (explore program 9 (atLoop line pat k 3 s 0 t)), ?_⟩
  cbv
  rw [ite_eq_left h]
  cbv
  rw [show s.ble (line.length.sub pat.length) = true from decide_eq_true fits]
  cbv

theorem exhausted (h : pat.length ≤ line.length) (past : ¬ s ≤ line.length - pat.length) :
    explore program 8 (atLoop line pat k 3 s 0 t) = done k false := by
  cbv
  rw [ite_eq_left h]
  cbv
  rw [show s.ble (line.length.sub pat.length) = false from decide_eq_false past]
  cbv
end

open Occurrence

-- The first i bytes agree. A mismatch eliminates this candidate.
theorem inner (i : Nat) (t : Scratch) (fits : s + pat.length ≤ line.length)
    (bound : line.length < 2 ^ program.bits)
    (hi : i ≤ pat.length) (same : agrees line pat s i) :
    (agrees line pat s pat.length ∧ Steps program (atLoop line pat k 6 s i t) (done k true)) ∨
    (¬ agrees line pat s pat.length ∧
      ∃ next, Steps program (atLoop line pat k 6 s i t) (atLoop line pat k 3 (s + 1) 0 next)) := by
  by_cases more : i < pat.length
  · have inLine : s + i < line.length := by omega
    obtain ⟨a, read⟩ := inspectByte line pat k s i t more
    obtain ⟨b, cmp⟩ := compareBytes line pat k s i a (Nat.lt_trans inLine bound)
      _ _ (List.getElem?_eq_getElem inLine) (List.getElem?_eq_getElem more)
    by_cases eq : line[s + i] = pat[i]
    · rw [ite_eq_left eq] at cmp
      obtain ⟨c, inc⟩ := advanceByte line pat k s i b (by omega)
      have extended : agrees line pat s (i + 1) := by
        intro j hj
        by_cases last : j = i
        · subst j
          rw [List.getElem?_eq_getElem inLine, List.getElem?_eq_getElem more, eq]
        · exact same j (by omega)
      have steps := (Steps.of_explore read).trans
        ((Steps.of_explore cmp).trans (Steps.of_explore inc))
      rcases inner (i + 1) c fits bound more extended with
        ⟨all, finish⟩ | ⟨wrong, next, retry⟩
      · exact .inl ⟨all, steps.trans finish⟩
      · exact .inr ⟨wrong, next, steps.trans retry⟩
    · rw [ite_eq_right eq] at cmp
      obtain ⟨c, retry⟩ := mismatch line pat k s i b more (by omega)
      refine .inr ⟨?_, c, (Steps.of_explore read).trans
        ((Steps.of_explore cmp).trans (Steps.of_explore retry))⟩
      intro all
      have atByte := all i more
      rw [List.getElem?_eq_getElem inLine, List.getElem?_eq_getElem more] at atByte
      exact eq (Option.some.inj atByte)
  · have finished : i = pat.length := by omega
    subst i
    exact .inl ⟨same, Steps.of_explore (full line pat k s t)⟩
termination_by pat.length - i
decreasing_by omega

-- All earlier offsets failed. The final possible offset is still a candidate.
theorem outer (s : Nat) (t : Scratch) (short : pat.length ≤ line.length)
    (bound : line.length < 2 ^ program.bits)
    (earlier : ∀ j, j < s → ¬ agrees line pat j pat.length) :
    ∃ hit : Bool, (hit = true ↔ contains line pat) ∧
      Steps program (atLoop line pat k 3 s 0 t) (done k hit) := by
  by_cases fits : s ≤ line.length - pat.length
  · obtain ⟨a, enter⟩ := candidate line pat k s t short fits
    have room : s + pat.length ≤ line.length := by omega
    rcases inner line pat k s 0 a room bound (Nat.zero_le _) (by intro j hj; omega) with
      ⟨same, finish⟩ | ⟨wrong, b, retry⟩
    · exact ⟨true, ⟨fun _ => ⟨s, room, same⟩, fun _ => rfl⟩,
        (Steps.of_explore enter).trans finish⟩
    · have failed : ∀ j, j < s + 1 → ¬ agrees line pat j pat.length := by
        intro j hj
        by_cases last : j = s
        · exact last ▸ wrong
        · exact earlier j (by omega)
      obtain ⟨hit, spec, rest⟩ := outer (s + 1) b short bound failed
      exact ⟨hit, spec, (Steps.of_explore enter).trans (retry.trans rest)⟩
  · refine ⟨false, ⟨by simp, ?_⟩, Steps.of_explore (exhausted line pat k s t short fits)⟩
    rintro ⟨j, room, same⟩
    exact (earlier j (by omega) same).elim
termination_by line.length - pat.length + 1 - s
decreasing_by omega

theorem search (hl : valid program line) :
    ∃ hit : Bool, (hit = true ↔ contains line pat) ∧
      Steps program (start line pat k) (done k hit) := by
  by_cases short : pat.length ≤ line.length
  · obtain ⟨t, enter⟩ := initial line pat k short
    have bound : line.length < 2 ^ program.bits := by
      simp [valid, Value.valid] at hl
      exact hl.1.2
    obtain ⟨hit, spec, rest⟩ := outer line pat k 0 t short bound (by intro j hj; omega)
    exact ⟨hit, spec, (Steps.of_explore enter).trans rest⟩
  · refine ⟨false, ⟨by simp, ?_⟩, Steps.of_explore (tooLong line pat k (by omega))⟩
    rintro ⟨j, room, _⟩
    omega

theorem total {p : Program} {m v trace} (h : Steps p (.running m) (.returned v trace)) :
    returns p m v trace :=
  ⟨h.finite, fun _ => h.remaining, h.noDivergence⟩

theorem correct : matcher program index := by
  refine ⟨checked, rfl, body, rfl, rfl, rfl, ?_⟩
  intro l p hl _
  obtain ⟨hit, spec, run⟩ := search l p [] hl
  exact ⟨hit, spec, total run⟩

theorem modelAgreement : MatchModel.agreesWith program index :=
  MatchModel.agreement correct

end Matcher
