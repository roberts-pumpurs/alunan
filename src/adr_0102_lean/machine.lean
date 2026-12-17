
namespace Subject
namespace MachineView

-- Scan the graph, including calls absent from the observed path.
def candidates (p : Program) (operation : List Nat) : List Site :=
  (p.root :: p.helpers).zipIdx.flatMap fun (d, caller) =>
    d.blocks.zipIdx.flatMap fun (b, block) =>
      b.code.zipIdx.filterMap fun (i, offset) =>
        match i.op with
        | .call (.handler name k _) _ =>
          if name = operation then some ⟨caller, block, offset, name, k⟩ else none
        | _ => none

theorem indexed (p : Program) (s : Site) (d : Definition) (b : Block)
    (i : Instruction) (args : List Nat) {contract : ReplyContract}
    (caller : p.lookup s.caller = some d) (block : d.blocks[s.block]? = some b)
    (offset : b.code[s.offset]? = some i) (op : i.op = .call (.handler s.operation s.handler contract) args) :
    s ∈ candidates p s.operation := by
  refine List.mem_flatMap.mpr ⟨(d, s.caller), List.mk_mem_zipIdx_iff_getElem?.mpr caller, ?_⟩
  refine List.mem_flatMap.mpr ⟨(b, s.block), List.mk_mem_zipIdx_iff_getElem?.mpr block, ?_⟩
  refine List.mem_filterMap.mpr ⟨(i, s.offset), List.mk_mem_zipIdx_iff_getElem?.mpr offset, ?_⟩
  simp [op]

theorem located {p : Program} {s : Site} {operation : List Nat}
    (found : s ∈ candidates p operation) :
    s.operation = operation ∧ ∃ d b i args contract, p.lookup s.caller = some d ∧
      d.blocks[s.block]? = some b ∧ b.code[s.offset]? = some i ∧
      i.op = .call (.handler s.operation s.handler contract) args := by
  obtain ⟨⟨d, caller⟩, hd, rest⟩ := List.mem_flatMap.mp found
  obtain ⟨⟨b, block⟩, hb, code⟩ := List.mem_flatMap.mp rest
  obtain ⟨⟨i, offset⟩, hi, hit⟩ := List.mem_filterMap.mp code
  dsimp only at hit
  split at hit
  · next name k contract args op =>
      split at hit
      · next same =>
          cases hit
          exact ⟨same, d, b, i, args, contract, List.mk_mem_zipIdx_iff_getElem?.mp hd,
            List.mk_mem_zipIdx_iff_getElem?.mp hb, List.mk_mem_zipIdx_iff_getElem?.mp hi, op⟩
      · contradiction
  · contradiction

-- Select only an unambiguous operation in this installed definition.
def select (p : Program) (caller : Nat) (operation : List Nat) : Option Site :=
  match (candidates p operation).filter (·.caller == caller) with
  | [s] => some s
  | _ => none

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

def extract (p : Program) (fuel : Nat) (entry : Option Machine) :
    Option (List Edge × State) := do
  guard p.wellFormed
  return record p fuel (.running (← entry))

theorem agrees (p : Program) (fuel : Nat) (entry : Option Machine) :
    (extract p fuel entry).map Prod.snd = (do
      guard p.wellFormed
      return explore p fuel (.running (← entry)) : Option State) := by
  unfold extract
  cases p.wellFormed <;> cases entry
  · rfl
  · rfl
  · rfl
  · exact congrArg some (recorded p fuel _).2

end MachineView

def machine (fuel : Nat) (args answers : List Value) :=
  MachineView.extract program fuel (program.entry args answers)

theorem machine_agrees (fuel : Nat) (args answers : List Value) :
    (machine fuel args answers).map Prod.snd = program.run fuel args answers :=
  MachineView.agrees program fuel _

def replayMachine (fuel : Nat) (args : List Value) (calls : List Call) :=
  MachineView.extract program fuel (program.replayEntry args calls)

theorem replayMachine_agrees (fuel : Nat) (args : List Value) (calls : List Call) :
    (replayMachine fuel args calls).map Prod.snd = program.replay fuel args calls :=
  MachineView.agrees program fuel _

end Subject
