
namespace Subject
namespace MachineView

-- List position distinguishes repeated visits to the same instruction.
structure Edge where
  before : Machine
  after : State
  deriving DecidableEq

def Edge.origin (e : Edge) : Nat × Nat × Nat :=
  let f := e.before.active
  (f.function, f.block, f.offset)

def Edge.events (e : Edge) := e.after.history.drop e.before.trace.length

-- Keep every instruction and exit. A running endpoint is a prefix.
def record (p : Program) : Nat → State → List Edge × State
  | fuel+1, .running m =>
    let next := step p m
    let rest := record p fuel next
    (⟨m, next⟩ :: rest.1, rest.2)
  | _, s => ([], s)

inductive Path (p : Program) : State → List Edge → State → Prop where
  | stop (s) : Path p s [] s
  | stepOf (m rest last) : Path p (step p m) rest last →
      Path p (.running m) (⟨m, step p m⟩ :: rest) last

theorem recorded (p : Program) (fuel : Nat) (s : State) :
    Path p s (record p fuel s).1 (explore p fuel s) ∧
    (record p fuel s).2 = explore p fuel s := by
  induction fuel generalizing s with
  | zero => exact ⟨.stop _, rfl⟩
  | succ n ih =>
    cases s with
    | running m => exact ⟨.stepOf _ _ _ (ih _).1, (ih _).2⟩
    | returned _ _ | stuck _ => exact ⟨.stop _, rfl⟩

theorem corresponds {p : Program} {s t : State} :
    Steps p s t ↔ ∃ edges, Path p s edges t := by
  constructor
  · intro h
    obtain ⟨n, rfl⟩ := h.finite
    exact ⟨_, (recorded p n s).1⟩
  · rintro ⟨edges, h⟩
    induction h with
    | stop => exact .refl _
    | stepOf m _ _ _ ih => exact .next m _ ih

theorem history {p : Program} {s t : State} {edges : List Edge}
    (path : Path p s edges t) :
    t.history = s.history ++ edges.flatMap Edge.events := by
  induction path with
  | stop => simp
  | stepOf m rest last _ ih =>
    rw [ih]
    rcases step_history p m with same | ⟨e, event⟩
    · simp [Edge.events, same, show (State.running m).history = m.trace from rfl]
    · simp [Edge.events, event, show (State.running m).history = m.trace from rfl]

def extract (p : Program) (fuel : Nat) (args answers : List Value) :
    Option (List Edge × State) := do
  guard p.wellFormed
  return record p fuel (.running (← p.entry args answers))

theorem agrees (p : Program) (fuel : Nat) (args answers : List Value) :
    (extract p fuel args answers).map Prod.snd = p.run fuel args answers := by
  unfold extract Program.run
  cases p.wellFormed <;> cases p.entry args answers
  · rfl
  · rfl
  · rfl
  · exact congrArg some (recorded p fuel _).2

end MachineView

def machine := MachineView.extract program

theorem machine_agrees (fuel : Nat) (args answers : List Value) :
    (machine fuel args answers).map Prod.snd = program.run fuel args answers :=
  MachineView.agrees program fuel args answers

end Subject
