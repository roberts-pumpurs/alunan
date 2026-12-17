import Fragments
import AlunanFinite

open Fragments Veil AlunanFinite

namespace FragmentCases

abbrev Kind := Kind_IndT
abbrev Snapshot := Fragments.State (FieldConcreteType Kind)
abbrev Frame := Fragments.Label Kind
abbrev Config := Theory Kind

private def nextState (th : Config) (s : Snapshot) (frame : Frame) : Option Snapshot := do
  match frame with
  | .StartText | .StartBinary =>
    guard (s.expected == .Idle)
    let k : Kind := if frame == .StartText then .Text else .Binary
    return {s with expected := k, active := k}
  | .Ping =>
    guard (s.active != .Idle)
    return {s with pinged := true, active := if th.corruptOnPing then .Binary else s.active}
  | .Continue =>
    guard (s.active != .Idle)
    return s
  | .Finish =>
    guard (s.active != .Idle)
    return {s with delivered := s.active, active := .Idle}

private def event (_ : Snapshot) (frame : Frame) (s : Snapshot) : Event :=
  let emit := fun name payload result =>
    Event.mk "peer" name payload result s!"Fragments.lean::action {name}"
  match frame with
  | .StartText => emit "StartText" "text" "start text"
  | .StartBinary => emit "StartBinary" "binary" "start binary"
  | .Ping => emit "Ping" "ping" s!"pong, active {reprStr s.active}"
  | .Continue => emit "Continue" "continuation" "append"
  | .Finish => emit "Finish" "final continuation" s!"deliver {reprStr s.delivered}"

private def ascii (s : String) : List Nat := s.toList.map Char.toNat

-- Fixed masks for short test frames on the replay stream and loopback.
private def masked (header : Nat) (payload : List Nat) : List Nat :=
  let mask := [37, 83, 91, 17]
  [header, 128 + payload.length] ++ mask ++ payload.zipWith (· ^^^ ·) mask

private def goingAway := [136, 2, 3, 233]

private def session : StreamPlan := {
  setup := {
    input := ascii ("GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\n" ++
      "Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n" ++
      "Sec-WebSocket-Version: 13\r\n\r\n")
    output := ascii ("HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\n" ++
      "Upgrade: websocket\r\nSec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n\r\n")
    interruptions := [⟨.cancelRead, 5, []⟩, ⟨.eof, 8, []⟩,
                      ⟨.timeoutRead, 21, []⟩, ⟨.timeoutWrite, 12, []⟩]
  }
  finish := ⟨masked 136 [3, 232], [136, 2, 3, 232],
    [⟨.cancelWait, 0, goingAway⟩, ⟨.cancelWrite, 2, []⟩]⟩
  schedules := [⟨4096, 4096⟩, ⟨2, 3⟩, ⟨1, 1⟩]
}

def exchange (prefixBytes chunk : List Nat) (frame : Frame) (s : Snapshot) : Exchange :=
  match frame with
  | .StartText => ⟨masked 1 chunk, [], [⟨.cancelRead, 1, goingAway⟩]⟩
  | .StartBinary => ⟨masked 2 chunk, [], [⟨.cancelRead, 1, goingAway⟩]⟩
  | .Ping => ⟨masked 137 chunk, [138, chunk.length] ++ chunk, [⟨.cancelWrite, 1, []⟩]⟩
  | .Continue => ⟨masked 0 chunk, [], [⟨.timeoutRead, 3, []⟩, ⟨.eof, 2, []⟩]⟩
  | .Finish =>
    let data := prefixBytes ++ chunk
    ⟨masked 128 chunk, [if s.delivered == .Text then 129 else 130, data.length] ++ data,
      [⟨.cancelRead, 6, goingAway⟩, ⟨.cancelWrite, 3, []⟩, ⟨.timeoutWrite, 3, []⟩,
       ⟨.writeZero, 3, []⟩]⟩

private def wire (_ : Snapshot) (frame : Frame) (s : Snapshot) : Exchange :=
  let chunk := match frame with
    | .StartText | .StartBinary => [97]
    | .Ping => [63]
    | .Continue => []
    | .Finish => [98]
  exchange [97] chunk frame s

private def scenario (th : Config) : Case Snapshot Frame th := {
  spec := ``Fragments.sameType
  system := (letI : LogSwitch := ⟨false⟩; enumerableTransitionSystem Kind th)
  picks := fun _ => (letI : LogSwitch := ⟨true⟩; pickSource Kind th)
  initial := { expected := .Idle, active := .Idle, pinged := false, delivered := .Idle }
  labels := [.StartText, .StartBinary, .Continue, .Ping, .Finish]
  reference := nextState th
  terminal := fun s => s.delivered != .Idle
  observe := event
  stream := some (session, wire)
  witness := [.StartText, .Ping, .Continue, .Finish]
  accepts := fun s => s.pinged && s.delivered == .Text
  assumptions := ["Valid frames", "Successful transfers", s!"corruptOnPing={th.corruptOnPing}"]
  bounds := ["1 fragmented message", "2 data types", "Payload bytes omitted"]
}

def interleaved := scenario { corruptOnPing := false }
def clobbered := scenario { corruptOnPing := true }

def pending (s : Snapshot) : Bool := s.active != .Idle
def endless := { interleaved with stream := none }
def eventuallyFinal := { endless with weakFair := [.Finish] }


theorem rememberFirst {s t : Snapshot} (frame : Frame)
    (step : interleaved.reference s frame = some t) :
    t.expected = match frame with
      | .StartText => .Text
      | .StartBinary => .Binary
      | _ => s.expected := by
  change nextState ⟨false⟩ s frame = some t at step
  cases frame <;> simp [nextState, guard] at step
  all_goals
    split at step <;> simp [failure] at step
    subst t
    rfl

private def consistent (s : Snapshot) : Prop :=
  (s.active = .Idle ∨ s.active = s.expected) ∧
  (s.delivered = .Idle ∨ s.delivered = s.expected)

private theorem preserve {s t : Snapshot} (frame : Frame)
    (ok : consistent s) (step : interleaved.reference s frame = some t) :
    consistent t := by
  change nextState ⟨false⟩ s frame = some t at step
  cases frame <;> simp [nextState, guard] at step
  all_goals
    split at step <;> simp [failure] at step
    subst t
    simp_all [consistent]

-- Session.readPhase starts fresh after delivery. A pending message keeps its state.
def ready (s : Snapshot) : Snapshot :=
  if s.delivered == .Idle then s else interleaved.initial

private theorem readyConsistent {s : Snapshot} (ok : consistent s) : consistent (ready s) := by
  unfold ready
  split
  · exact ok
  · exact ⟨Or.inl rfl, Or.inl rfl⟩

-- Index by connection identity. A reuse of a socket number is a new identity.
inductive Sessions : (Nat → Snapshot) → Prop where
  | start : Sessions (fun _ => interleaved.initial)
  | advance {before : Nat → Snapshot} {after : Snapshot} (id : Nat) (frame : Frame)
      (history : Sessions before)
      (step : interleaved.reference (ready (before id)) frame = some after) :
      Sessions (fun i => if i = id then after else before i)

private theorem allConsistent {sessions : Nat → Snapshot}
    (history : Sessions sessions) : ∀ i, consistent (sessions i) := by
  induction history with
  | start => exact fun _ => ⟨Or.inl rfl, Or.inl rfl⟩
  | advance id frame _ step ih =>
    intro i
    dsimp only
    split
    · exact preserve frame (readyConsistent (ih id)) step
    · exact ih i

theorem sameTypeAcrossSessions {sessions : Nat → Snapshot}
    (history : Sessions sessions) (id : Nat) :
    Fragments.sameType (⟨false⟩ : Config) (sessions id) :=
  (allConsistent history id).2

theorem finishEcho {sessions : Nat → Snapshot} (history : Sessions sessions)
    (id : Nat) {after : Snapshot} (data chunk : List Nat)
    (step : interleaved.reference (ready (sessions id)) .Finish = some after) :
    after.active = .Idle ∧ after.delivered ≠ .Idle ∧
    (exchange data chunk .Finish after).output =
      [if (sessions id).expected == .Text then 0x81 else 0x82, (data ++ chunk).length] ++
        (data ++ chunk) := by
  have ok := (allConsistent history id).1
  change nextState ⟨false⟩ (ready (sessions id)) .Finish = some after at step
  unfold ready at step
  split at step
  · simp [nextState, guard] at step
    split at step <;> simp [failure] at step
    subst after
    refine ⟨rfl, ?_, ?_⟩
    · change (sessions id).active ≠ .Idle
      grind
    · simp_all [exchange]
  · contradiction

theorem finishOpcode {sessions : Nat → Snapshot} (history : Sessions sessions)
    (id : Nat) {after : Snapshot}
    (step : interleaved.reference (ready (sessions id)) .Finish = some after) :
    (interleaved.stream.bind fun (_, encode) =>
      (encode (ready (sessions id)) .Finish after).output.head?) =
      some (if (sessions id).expected == .Text then 0x81 else 0x82) := by
  change (exchange [97] [98] .Finish after).output.head? = _
  rw [(finishEcho history id [97] [98] step).2.2]
  rfl

end FragmentCases
