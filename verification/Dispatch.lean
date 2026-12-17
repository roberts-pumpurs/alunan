import FragmentCases

open FragmentCases

namespace Dispatch

-- Slots are local to each worker. Admission numbers span the test run.
structure Binding where
  admission : Nat
  worker : Nat
  slot : Nat
  fd : Nat
  base : Nat
  message : Nat
  stack : Nat
  fragment : Nat
  limit : Nat
  deriving DecidableEq

def Binding.valid (b : Binding) : Bool :=
  b.base ≤ b.message && b.message + 1048576 ≤ b.stack &&
  b.stack ≤ b.fragment && b.fragment < b.limit

def separate (a b : Binding) : Bool :=
  a.admission != b.admission && a.fd != b.fd &&
  (a.worker != b.worker || a.slot != b.slot) &&
  (a.limit ≤ b.base || b.limit ≤ a.base)

def tag : Kind → Nat
  | .Idle => 0
  | .Text => 1
  | .Binary => 2

structure Progress where
  active : Nat
  used : Nat
  validated : Nat

structure Message where
  state : Snapshot
  data : List Nat

def emptyMessage : Message := ⟨interleaved.initial, []⟩

def octets (data : List Nat) : ByteArray := ⟨(data.map Nat.toUInt8).toArray⟩

-- A lone lead byte can still take any legal second byte. After that,
-- 0x80 can fill every missing position. Lean checks the supplied bytes.
def incomplete : List Nat → Bool
  | [a] => 0xc2 ≤ a && a ≤ 0xf4
  | [a, b] =>
    0xe0 ≤ a && (octets ([a, b, 0x80] ++ if a < 0xf0 then [] else [0x80])).validateUTF8
  | [a, b, c] => 0xf0 ≤ a && (octets [a, b, c, 0x80]).validateUTF8
  | _ => false

def utf8Prefix (data : List Nat) : Option Nat :=
  if (octets data).validateUTF8 then some data.length
  else [1, 2, 3].findSome? fun n =>
    let k := data.length - n
    if incomplete (data.drop k) && (octets (data.take k)).validateUTF8 then some k else none

theorem validPrefix {data : List Nat} {n : Nat} (ok : utf8Prefix data = some n) :
    n ≤ data.length ∧ (octets (data.take n)).IsValidUTF8 ∧
    (n = data.length ∨ incomplete (data.drop n)) := by
  unfold utf8Prefix at ok
  split at ok
  · next valid =>
    cases ok
    simp [ByteArray.validateUTF8_eq_true_iff.mp valid]
  · obtain ⟨k, _, found⟩ := List.exists_of_findSome?_eq_some ok
    dsimp at found
    split at found
    · next part =>
      cases found
      simp only [Bool.and_eq_true, ByteArray.validateUTF8_eq_true_iff] at part
      exact ⟨Nat.sub_le _ _, part.2, Or.inr part.1⟩
    · contradiction

def represents (p : Progress) (m : Message) : Bool :=
  p.active == tag m.state.active && p.used == m.data.length &&
  (if m.state.active == .Text then utf8Prefix m.data == some p.validated else p.validated == 0)

structure Sample where
  actor : Nat
  storage : Binding
  frame : Frame
  input : List Nat
  output : List Nat
  entry : Progress
  result : Progress
  chunk : List Nat

def Sample.update (s : Sample) (before : Message) (next : Snapshot) : Message :=
  ⟨next, match s.frame with
    | .StartText | .StartBinary => s.chunk
    | .Continue => before.data ++ s.chunk
    | .Ping => before.data
    | .Finish => []⟩

-- The finite fixture zips one mask with a short payload. Native frames
-- repeat the key and encode the length of each fragment independently.
def lengthBytes (flag n : Nat) : List Nat :=
  if n < 126 then [flag + n]
  else if n ≤ 65535 then [flag + 126, n / 256, n % 256]
  else (flag + 127) :: [56, 48, 40, 32, 24, 16, 8, 0].map fun k => (n >>> k) % 256

def masked (frame : Frame) (chunk : List Nat) : List Nat :=
  let header := match frame with
    | .StartText => 1
    | .StartBinary => 2
    | .Continue => 0
    | .Finish => 128
    | .Ping => 137
  let key := [37, 83, 91, 17]
  header :: (lengthBytes 128 chunk.length ++ key ++
    chunk.mapIdx fun i byte => byte ^^^ key[i % 4]'(Nat.mod_lt i (by decide)))

def reply (before : Message) (next : Snapshot) (s : Sample) : List Nat :=
  match s.frame with
  | .Ping => [138, s.chunk.length] ++ s.chunk
  | .Finish =>
    let data := before.data ++ s.chunk
    (if next.delivered == .Text then 0x81 else 0x82) :: (lengthBytes 0 data.length ++ data)
  | _ => []

def matchesInput (before : Message) (s : Sample) : Bool :=
  s.chunk.all (· < 256) &&
    (if s.frame == .Ping then decide (s.chunk.length ≤ 125)
     else decide (before.data.length + s.chunk.length ≤ 1048576)) &&
    masked s.frame s.chunk == s.input && represents s.entry before

def matchesStep (before : Message) (next : Snapshot) (s : Sample) : Bool :=
  matchesInput before s &&
    (s.frame != .Finish || before.state.active != .Text ||
      (octets (before.data ++ s.chunk)).validateUTF8) &&
    reply before next s == s.output && represents s.result (s.update before next)

-- append leaves state alone on error. finish resets it before checking the suffix.
def rejectsText (before : Message) (s : Sample) : Bool :=
  let data := before.data ++ s.chunk
  before.state.active == .Text && matchesInput before s &&
    s.output == [136, 2, 3, 239] &&
    match s.frame with
    | .Continue => (utf8Prefix data).isNone && represents s.result before
    | .Finish => !(octets data).validateUTF8 && represents s.result emptyMessage
    | _ => false

abbrev Pool := Nat → Message

inductive Action where
  | admit (b : Binding)
  | frame (s : Sample) (recipient : Option Nat)
  | retire (b : Binding) (invalid : Option (Sample × Nat) := none)

structure State where
  live : List Binding
  seen : List Nat
  pool : Pool

def initial : State := ⟨[], [], fun _ => emptyMessage⟩

def Sample.destination (s : Sample) : Option Nat :=
  if s.output.isEmpty then none else some s.actor

def step (p : State) : Action → Option State
  | .admit b =>
    if b.admission ∉ p.seen ∧ b.valid ∧ ∀ a ∈ p.live, separate b a then
      some {p with live := b :: p.live, seen := b.admission :: p.seen}
    else none
  | .frame s recipient => do
    guard (s.storage ∈ p.live ∧ s.actor = s.storage.admission ∧ recipient = s.destination)
    let next ← interleaved.reference (ready (p.pool s.actor).state) s.frame
    guard (matchesStep (p.pool s.actor) next s)
    return {p with pool := fun i => if i = s.actor then s.update (p.pool s.actor) next else p.pool i}
  | .retire b invalid =>
    if b ∈ p.live ∧ (match invalid with
      | none => true
      | some (s, recipient) => s.storage == b && s.actor == b.admission &&
          recipient == s.actor && rejectsText (p.pool s.actor) s) = true then
      some {p with live := p.live.filter (·.admission != b.admission)}
    else none

def replay (p : State) (xs : List Action) := xs.foldlM step p

structure Invariant (p : State) : Prop where
  storage : ∀ b ∈ p.live, b.valid ∧ b.admission ∈ p.seen
  apart : p.live.Pairwise fun b a => separate b a
  fresh : ∀ i ∉ p.seen, p.pool i = emptyMessage
  history : Sessions (fun i => (p.pool i).state)

theorem frameStep {p q : State} {s : Sample} {recipient}
    (ok : step p (.frame s recipient) = some q) :
    s.storage ∈ p.live ∧ s.actor = s.storage.admission ∧ recipient = s.destination ∧
    ∃ next, interleaved.reference (ready (p.pool s.actor).state) s.frame = some next ∧
      matchesStep (p.pool s.actor) next s ∧
      q = {p with pool := fun i => if i = s.actor then s.update (p.pool s.actor) next else p.pool i} := by
  simp [step, guard] at ok
  split at ok
  · next bound =>
    simp at ok
    obtain ⟨next, ref, bytes⟩ := Option.bind_eq_some_iff.mp ok
    simp [failure] at bytes
    split at bytes
    · next matchBytes =>
      simp at bytes
      exact ⟨bound.1, bound.2.1, bound.2.2, next, ref, matchBytes, bytes.symm⟩
    · contradiction
  · contradiction

theorem Invariant.preserve {p q : State} {e : Action} (inv : Invariant p)
    (ok : step p e = some q) : Invariant q := by
  cases e with
  | admit b =>
    simp [step] at ok
    obtain ⟨⟨_, valid, apart⟩, rfl⟩ := ok
    refine ⟨?_, List.pairwise_cons.mpr ⟨apart, inv.apart⟩, ?_, inv.history⟩
    · intro a ha
      rcases List.mem_cons.mp ha with rfl | mem
      · exact ⟨valid, .head _⟩
      · exact ⟨(inv.storage a mem).1, .tail _ (inv.storage a mem).2⟩
    · exact fun i unseen => inv.fresh i (fun mem => unseen (.tail _ mem))
  | retire b invalid =>
    simp [step] at ok
    obtain ⟨_, rfl⟩ := ok
    exact ⟨fun a mem => inv.storage a (List.mem_filter.mp mem).1,
      inv.apart.filter _, inv.fresh, inv.history⟩
  | frame s recipient =>
    obtain ⟨mem, actor, _, next, ref, _, rfl⟩ := frameStep ok
    refine ⟨inv.storage, inv.apart, ?_, ?_⟩
    · intro i unseen
      have other : i ≠ s.actor := by
        intro eq
        exact unseen (by rw [eq, actor]; exact (inv.storage _ mem).2)
      exact (ite_eq_right other).trans (inv.fresh i unseen)
    · simp only [apply_ite Message.state, Sample.update]
      exact .advance _ _ inv.history ref

theorem checked {p q : State} {xs : List Action} (inv : Invariant p)
    (run : replay p xs = some q) : Invariant q := by
  induction xs generalizing p with
  | nil => simp [replay] at run; exact run ▸ inv
  | cons e xs ih =>
    rw [replay, List.foldlM_cons] at run
    obtain ⟨r, first, rest⟩ := Option.bind_eq_some_iff.mp run
    exact ih (inv.preserve first) rest

theorem starts : Invariant initial :=
  ⟨by simp [initial], .nil, fun _ _ => rfl, .start⟩

theorem prefixes {q : State} {xs ys : List Action}
    (run : replay initial (xs ++ ys) = some q) :
    ∃ p, replay initial xs = some p ∧ Invariant p ∧ replay p ys = some q := by
  rw [replay, List.foldlM_append] at run
  obtain ⟨p, first, rest⟩ := Option.bind_eq_some_iff.mp run
  exact ⟨p, first, checked starts first, rest⟩

def Action.affects (i : Nat) : Action → Prop
  | .admit _ => False
  | .frame s _ => s.actor = i
  | .retire b _ => b.admission = i

theorem untouched {p q : State} {xs : List Action} {b : Binding}
    (run : replay p xs = some q) (live : b ∈ p.live)
    (other : ∀ e ∈ xs, ¬ e.affects b.admission) :
    b ∈ q.live ∧ q.pool b.admission = p.pool b.admission := by
  induction xs generalizing p with
  | nil => simp [replay] at run; subst q; exact ⟨live, rfl⟩
  | cons e xs ih =>
    rw [replay, List.foldlM_cons] at run
    obtain ⟨r, first, rest⟩ := Option.bind_eq_some_iff.mp run
    have once : b ∈ r.live ∧ r.pool b.admission = p.pool b.admission := by
      have diff := other e (.head _)
      cases e with
      | admit a =>
        simp [step] at first
        rw [← first.2]
        exact ⟨.tail _ live, rfl⟩
      | retire a invalid =>
        simp [step] at first
        rw [← first.2]
        exact ⟨List.mem_filter.mpr ⟨live, bne_iff_ne.mpr (Ne.symm diff)⟩, rfl⟩
      | frame s recipient =>
        obtain ⟨_, _, _, _, _, _, rfl⟩ := frameStep first
        exact ⟨live, ite_eq_right (Ne.symm diff)⟩
    obtain ⟨last, eq⟩ := ih rest once.1 (fun a mem => other a (.tail _ mem))
    exact ⟨last, eq.trans once.2⟩

def State.retired (p : State) (i : Nat) : Prop :=
  i ∈ p.seen ∧ ∀ b ∈ p.live, b.admission ≠ i

theorem retirement {p q : State} {b : Binding} {invalid} (inv : Invariant p)
    (ok : step p (.retire b invalid) = some q) :
    q.retired b.admission ∧ q.pool = p.pool := by
  simp [step] at ok
  obtain ⟨⟨mem, _⟩, rfl⟩ := ok
  exact ⟨⟨(inv.storage b mem).2, fun _ h => by simpa using (List.mem_filter.mp h).2⟩, rfl⟩

theorem staysRetired {p q : State} {xs : List Action} {i : Nat}
    (old : p.retired i) (run : replay p xs = some q) :
    q.retired i ∧ q.pool i = p.pool i := by
  induction xs generalizing p with
  | nil => simp [replay] at run; subst q; exact ⟨old, rfl⟩
  | cons e xs ih =>
    rw [replay, List.foldlM_cons] at run
    obtain ⟨r, first, rest⟩ := Option.bind_eq_some_iff.mp run
    have once : r.retired i ∧ r.pool i = p.pool i := by
      cases e with
      | admit b =>
        simp [step] at first
        obtain ⟨⟨fresh, _⟩, rfl⟩ := first
        refine ⟨⟨.tail _ old.1, ?_⟩, rfl⟩
        intro a mem
        rcases List.mem_cons.mp mem with rfl | live
        · exact fun eq => fresh (eq.symm ▸ old.1)
        · exact old.2 _ live
      | retire b invalid =>
        simp [step] at first
        obtain ⟨_, rfl⟩ := first
        exact ⟨⟨old.1, fun a mem => old.2 a (List.mem_filter.mp mem).1⟩, rfl⟩
      | frame s recipient =>
        obtain ⟨mem, actor, _, _, _, _, rfl⟩ := frameStep first
        exact ⟨old, ite_eq_right (by rw [actor]; exact (old.2 _ mem).symm)⟩
    obtain ⟨last, eq⟩ := ih once.1 rest
    exact ⟨last, eq.trans once.2⟩

theorem liveOrRetired {p q : State} {xs : List Action} {b : Binding}
    (inv : Invariant p) (live : b ∈ p.live) (run : replay p xs = some q) :
    b ∈ q.live ∨ q.retired b.admission := by
  induction xs generalizing p with
  | nil => simp [replay] at run; exact .inl (run ▸ live)
  | cons e xs ih =>
    rw [replay, List.foldlM_cons] at run
    obtain ⟨r, first, rest⟩ := Option.bind_eq_some_iff.mp run
    have next := ih (inv.preserve first)
    cases e with
    | admit a =>
      simp [step] at first
      exact next (by rw [← first.2]; exact .tail _ live) rest
    | frame s recipient =>
      obtain ⟨_, _, _, _, _, _, rfl⟩ := frameStep first
      exact next live rest
    | retire a invalid =>
      by_cases same : b.admission = a.admission
      · rw [same]
        exact .inr (staysRetired (retirement inv first).1 rest).1
      simp [step] at first
      exact next (by rw [← first.2]; exact List.mem_filter.mpr ⟨live, bne_iff_ne.mpr same⟩) rest

-- A byte of the message array or the fragment tag on the task stack.
def Binding.owns (b : Binding) (addr : Nat) : Prop :=
  b.message ≤ addr ∧ addr < b.message + 1048576 ∨ addr = b.fragment

theorem disjoint {p : State} (inv : Invariant p) {a b : Binding}
    (ha : a ∈ p.live) (hb : b ∈ p.live) (diff : a ≠ b) :
    a.admission ≠ b.admission ∧ a.fd ≠ b.fd ∧ (a.worker, a.slot) ≠ (b.worker, b.slot) ∧
    (a.limit ≤ b.base ∨ b.limit ≤ a.base) ∧ ∀ addr, a.owns addr → ¬ b.owns addr := by
  have pairs := inv.apart.imp (S := fun x y => x ≠ y → separate x y = true) (fun h _ => h)
  have both := pairs.forall_of_forall_of_flip (fun _ _ h => (h rfl).elim)
    (inv.apart.imp (by
      intro x y h _
      simp [separate, ne_comm, or_comm] at h ⊢
      exact h))
  have apart := both ha hb diff
  simp [separate] at apart
  obtain ⟨⟨⟨id, fd⟩, slot⟩, bounds⟩ := apart
  refine ⟨id, fd, ?_, bounds, ?_⟩
  · simp; grind
  · intro addr left right
    have va := (inv.storage a ha).1
    have vb := (inv.storage b hb).1
    simp [Binding.valid] at va vb
    unfold Binding.owns at left right
    omega

theorem admission {p q : State} {b : Binding} (inv : Invariant p)
    (ok : step p (.admit b) = some q) :
    b.admission ∉ p.seen ∧ p.pool b.admission = emptyMessage ∧ q.pool = p.pool ∧ b ∈ q.live := by
  simp [step] at ok
  obtain ⟨⟨fresh, _⟩, rfl⟩ := ok
  exact ⟨fresh, inv.fresh _ fresh, rfl, .head _⟩

theorem textProgress {p q : State} {s : Sample} {recipient}
    (ok : step p (.frame s recipient) = some q)
    (text : (q.pool s.actor).state.active = .Text) :
    s.result.used = (q.pool s.actor).data.length ∧
    utf8Prefix (q.pool s.actor).data = some s.result.validated := by
  obtain ⟨_, _, _, next, _, bytes, rfl⟩ := frameStep ok
  have result := (Bool.and_eq_true_iff.mp bytes).2
  simp at text ⊢
  simp [represents, text] at result
  exact ⟨result.1.2, result.2⟩

theorem textFinish {p q : State} {s : Sample} {recipient}
    (ok : step p (.frame s recipient) = some q) (last : s.frame = .Finish)
    (text : (p.pool s.actor).state.active = .Text) :
    (octets ((p.pool s.actor).data ++ s.chunk)).IsValidUTF8 := by
  obtain ⟨_, _, _, next, _, bytes, _⟩ := frameStep ok
  simp [matchesStep, last, text] at bytes
  exact bytes.1.1.2

theorem invalidText {p q : State} {b : Binding} {s : Sample} {recipient}
    (ok : step p (.retire b (some (s, recipient))) = some q) :
    s.storage = b ∧ s.actor = b.admission ∧ recipient = s.actor ∧
    s.output = [136, 2, 3, 239] ∧
    ¬(octets ((p.pool s.actor).data ++ s.chunk)).IsValidUTF8 := by
  simp [step, rejectsText] at ok
  obtain ⟨⟨_, ⟨⟨⟨storage, actor⟩, dest⟩, ⟨⟨_, close⟩, bad⟩⟩⟩, _⟩ := ok
  refine ⟨storage, actor, dest, close, ?_⟩
  intro valid
  cases h : s.frame <;> simp [h, utf8Prefix, valid] at bad

theorem inMessage {p q : State} {s : Sample} {recipient}
    (ok : step p (.frame s recipient) = some q)
    (middle : s.frame = .Continue ∨ s.frame = .Ping) :
    (q.pool s.actor).state.expected = (p.pool s.actor).state.expected ∧
    (q.pool s.actor).data = (p.pool s.actor).data ++
      (if s.frame = .Continue then s.chunk else []) := by
  obtain ⟨_, _, _, next, ref, _, rfl⟩ := frameStep ok
  unfold ready at ref
  rcases middle with h | h <;> rw [h] at ref <;> split at ref
  all_goals first | contradiction | simp [Sample.update, h]; exact rememberFirst _ ref

theorem ping {p q : State} {s : Sample} {recipient}
    (ok : step p (.frame s recipient) = some q) (control : s.frame = .Ping) :
    s.chunk.length ≤ 125 ∧ recipient = some s.actor ∧
    s.output = [138, s.chunk.length] ++ s.chunk ∧
    (q.pool s.actor).data = (p.pool s.actor).data ∧
    q.live = p.live ∧ ∀ i ≠ s.actor, q.pool i = p.pool i := by
  obtain ⟨_, _, dest, next, _, bytes, rfl⟩ := frameStep ok
  simp [matchesStep, matchesInput, reply, control] at bytes
  have sent := bytes.1.2.symm
  exact ⟨bytes.1.1.1.1.2, by simp [dest, Sample.destination, sent], sent,
    by simp [Sample.update, control], rfl, fun _ diff => ite_eq_right diff⟩

theorem finish {p q : State} {s : Sample} {recipient} (inv : Invariant p)
    (ok : step p (.frame s recipient) = some q) (last : s.frame = .Finish) :
    let data := (p.pool s.actor).data ++ s.chunk
    recipient = some s.actor ∧
    s.output = (if (p.pool s.actor).state.expected == .Text then 0x81 else 0x82) ::
      (lengthBytes 0 data.length ++ data) ∧
    q.live = p.live ∧ q.seen = p.seen ∧
    (q.pool s.actor).data = [] ∧ ready (q.pool s.actor).state = interleaved.initial := by
  obtain ⟨_, _, dest, next, ref, bytes, rfl⟩ := frameStep ok
  rw [last] at ref
  obtain ⟨_, delivered, echo⟩ := finishEcho inv.history s.actor (p.pool s.actor).data s.chunk ref
  simp only [matchesStep, Bool.and_eq_true, beq_iff_eq, last] at bytes
  have opcode := (List.cons.inj echo).1
  have sent := bytes.1.2.symm
  simp only [reply, last, opcode] at sent
  exact ⟨by simp [dest, Sample.destination, sent], sent, rfl, rfl,
    by simp [Sample.update, last], by simp [Sample.update, ready, delivered]⟩

theorem nextMessage {p q r t : State} {a b : Sample} {first second} {xs : List Action}
    (inv : Invariant p) (done : step p (.frame a first) = some q) (last : a.frame = .Finish)
    (between : replay q xs = some r) (other : ∀ e ∈ xs, ¬ e.affects a.actor)
    (start : step r (.frame b second) = some t) (same : b.actor = a.actor) :
    b.storage = a.storage ∧ (t.pool b.actor).data = b.chunk ∧
    ((b.frame = .StartText ∧ (t.pool b.actor).state.expected = .Text) ∨
     (b.frame = .StartBinary ∧ (t.pool b.actor).state.expected = .Binary)) := by
  obtain ⟨live, actor, _⟩ := frameStep done
  obtain ⟨_, _, kept, _, _, fresh⟩ := finish inv done last
  obtain ⟨still, unchanged⟩ := untouched between (kept.symm ▸ live : a.storage ∈ q.live)
    (by rw [← actor]; exact other)
  rw [← actor] at unchanged
  obtain ⟨here, id, _, next, ref, _, rfl⟩ := frameStep start
  have bound : b.storage = a.storage := by
    by_contra diff
    exact (disjoint (checked (inv.preserve done) between) here still diff).1
      (id.symm.trans (same.trans actor))
  rw [same, unchanged, fresh] at ref
  cases h : b.frame <;> rw [h] at ref
  · have eq := Option.some.inj ref
    subst next
    exact ⟨bound, by simp [Sample.update, h], Or.inl ⟨rfl, by simp; rfl⟩⟩
  · have eq := Option.some.inj ref
    subst next
    exact ⟨bound, by simp [Sample.update, h], Or.inr ⟨rfl, by simp; rfl⟩⟩
  all_goals contradiction

-- The two original native schedules use the same event replay.
def reads (samples : List Sample) : List Action :=
  samples.map fun s => .frame s s.destination

def openPair (a b : Binding) (samples : List Sample) : List Action :=
  [.admit a] ++ reads (samples.take 1) ++ [.admit b] ++ reads (samples.drop 1)

def complete (q : State) (a b : Binding) : Bool :=
  (q.pool a.admission).state.delivered != .Idle && (q.pool b.admission).state.delivered != .Idle

def Delivered (q : State) (a b : Binding) : Prop :=
  ∀ i, i = a.admission ∨ i = b.admission →
    (q.pool i).state.delivered = (q.pool i).state.expected ∧ (q.pool i).state.delivered ≠ .Idle

theorem delivered {q : State} {a b : Binding} (inv : Invariant q)
    (done : complete q a b) : Delivered q a b := by
  intro i hi
  have same := sameTypeAcrossSessions inv.history i
  change (q.pool i).state.delivered = .Idle ∨ (q.pool i).state.delivered = (q.pool i).state.expected at same
  simp [complete] at done
  have sent : (q.pool i).state.delivered ≠ .Idle := by rcases hi with rfl | rfl <;> simp_all
  exact ⟨same.resolve_left sent, sent⟩

def accepts (a b : Binding) (samples : List Sample) : Bool :=
  match replay initial (openPair a b samples) with
  | none => false
  | some q => complete q a b

def Verified (a b : Binding) (samples : List Sample) : Prop :=
  ∃ q, replay initial (openPair a b samples) = some q ∧ Invariant q ∧ Delivered q a b

theorem refines {a b : Binding} {samples : List Sample} (h : accepts a b samples) :
    Verified a b samples := by
  unfold accepts at h
  split at h
  · contradiction
  · next q run => exact ⟨q, run, checked starts run, delivered (checked starts run) h⟩

def replaces (a b c : Binding) : Prop :=
  a.worker = c.worker ∧ a.slot = c.slot ∧ a.admission < b.admission ∧ b.admission < c.admission

instance (a b c : Binding) : Decidable (replaces a b c) := by unfold replaces; infer_instance

def reuse (a b c : Binding) (earlier later : List Sample) : Bool :=
  decide (replaces a b c) && match replay initial (openPair a b earlier) with
    | none => false
    | some p => pending (p.pool a.admission).state && pending (p.pool b.admission).state &&
      match replay p (.retire a :: .admit c :: reads later) with
      | none => false
      | some q => complete q c b

def Reused (a b c : Binding) (earlier later : List Sample) : Prop :=
  replaces a b c ∧ ∃ p q, replay initial (openPair a b earlier) = some p ∧
    pending (p.pool a.admission).state ∧ pending (p.pool b.admission).state ∧
    p.pool c.admission = emptyMessage ∧
    replay p (.retire a :: .admit c :: reads later) = some q ∧
    q.pool a.admission = p.pool a.admission ∧ Invariant q ∧ Delivered q c b

theorem reused {a b c : Binding} {earlier later : List Sample}
    (h : reuse a b c earlier later) : Reused a b c earlier later := by
  obtain ⟨slots, done⟩ := Bool.and_eq_true_iff.mp h
  cases first : replay initial (openPair a b earlier) with
  | none => simp [first] at done
  | some p =>
    cases second : replay p (.retire a :: .admit c :: reads later) with
    | none => simp [first, second] at done
    | some q =>
      simp only [first, second, Bool.and_eq_true] at done
      have left := checked starts first
      have right := checked left second
      refine ⟨of_decide_eq_true slots, p, q, first, done.1.1, done.1.2, ?_, second, ?_,
        right, delivered right done.2⟩
      all_goals
        rw [replay, List.foldlM_cons] at second
        obtain ⟨r, close, rest⟩ := Option.bind_eq_some_iff.mp second
        obtain ⟨old, same⟩ := retirement left close
      · rw [List.foldlM_cons] at rest
        obtain ⟨_, openNew, _⟩ := Option.bind_eq_some_iff.mp rest
        rw [← same]
        exact (admission (left.preserve close) openNew).2.1
      · rw [← same]
        exact (staysRetired old rest).2

end Dispatch
