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

private def scenario (th : Config) : Case Snapshot Frame th := {
  spec := ``Fragments.sameType
  system := (letI : LogSwitch := ⟨false⟩; enumerableTransitionSystem Kind th)
  picks := fun _ => (letI : LogSwitch := ⟨true⟩; pickSource Kind th)
  initial := { expected := .Idle, active := .Idle, pinged := false, delivered := .Idle }
  labels := [.StartText, .StartBinary, .Continue, .Ping, .Finish]
  reference := nextState th
  terminal := fun s => s.delivered != .Idle
  observe := event
  witness := [.StartText, .Ping, .Continue, .Finish]
  accepts := fun s => s.pinged && s.delivered == .Text
  assumptions := ["Valid frames", "Successful transfers", s!"corruptOnPing={th.corruptOnPing}"]
  bounds := ["1 fragmented message", "2 data types", "Payload bytes omitted"]
}

def interleaved := scenario { corruptOnPing := false }
def clobbered := scenario { corruptOnPing := true }

end FragmentCases
