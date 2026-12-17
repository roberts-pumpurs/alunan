import MachineRoot
open Alunan.V3 Subject

namespace StreamChecks

private def input : List Nat := "abc\na".toList.map Char.toNat

private def read (xs : List Nat) := Event.input 8192 (.bytes xs)
private def write (xs : List Nat) := Event.output xs none

-- Compute the reports from the whole input, independently of the read boundary.
def success (cut : Nat) : List Event :=
  let lines := input.splitOn 10
  let complete := lines.dropLast.map write
  let suffix := lines.getLast?.getD []
  let first := input.take cut
  let rest := input.drop cut
  let tail := [read [], write suffix]
  if cut ≥ 4 then
    [read first] ++ complete ++ (if rest.isEmpty then [] else [read rest]) ++
      [.growth 1 true none] ++ tail ++ [.cleanup (some ⟨1, 1, suffix⟩)]
  else
    let start := [read first, .growth cut true none, read rest]
    let finish := complete ++ tail
    if cut == 3 then start ++ finish ++ [.cleanup (some ⟨1, 3, suffix⟩)]
    else
      let capacity := if cut == 1 then 3 else 4
      start ++ [.growth capacity true (some ⟨1, cut, first⟩)] ++ finish ++
        [.cleanup (some ⟨2, capacity, suffix⟩)]

def refusal (request : Nat) : List Event :=
  let first := input.take 2
  if request == 1 then [read first, .growth 2 false none, .cleanup none]
  else [read first, .growth 2 true none, read (input.drop 2),
        .growth 4 false none, .cleanup (some ⟨1, 2, first⟩)]

def cancelled : List Event :=
  [read [97], .growth 1 true none, .input 8192 (.error .Cancelled),
   .cleanup (some ⟨1, 1, [97]⟩)]

def brokenPipe : List Event :=
  [read [97], .growth 1 true none, read [], .output [97] (some .BrokenPipe),
   .cleanup (some ⟨1, 1, [97]⟩)]

-- Supply only the external decisions. The machine computes the request sizes,
-- line contents, block identities and release snapshots.
def observe (expected : List Event) : Option (Value × List Event) := do
  let replies := expected.filterMap fun e => match e with
    | .input _ r => some (HostReply.read r)
    | .output _ w => some (.write w)
    | .growth _ ok _ => some (.allocate ok)
    | _ => none
  let entry := program.hostEntry [.bytes [97], .allocator] replies
  let (_, .returned v events) ← MachineView.extract program 640 entry | none
  return (v, events.filter fun e => match e with
    | .request .. | .reply .. => false
    | _ => true)

def hit := Value.ok (.scalar .bool 1)

-- Both runtime probes identify a released pointer by its allocation request.
private def release : Option Alunan.V3.Buffer → String
  | none => ""
  | some b => s!" free {b.request} {b.bytes}"

private def render : Event → String
  | .input n (.bytes data) => s!" read {n} {data}"
  | .input n (.error .Cancelled) => s!" read {n} Cancelled"
  | .output data (some .BrokenPipe) => s!" write {data} BrokenPipe"
  | .output data none => s!" write {data}"
  | .growth n ok old => s!" alloc {n}" ++ (if ok then "" else " failed") ++ release old
  | .cleanup old => release old
  | _ => " unexpected event"

def trace (expected : List Event) : String := Id.run do
  let some (result, events) := observe expected
    | return "incomplete run"
  let status := match result with
    | .ok (.scalar .bool 1) => " Some(Ok(true))"
    | .error .memory => " Some(Err(OutOfMemory))"
    | .error (.read .Cancelled) => " Some(Err(ReadCancelled))"
    | .error (.write .BrokenPipe) => " Some(Err(Write(BrokenPipe)))"
    | _ => " unexpected result"
  return String.join (events.map render) ++ status

end StreamChecks
