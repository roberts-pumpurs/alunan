import Veil

set_option veil.deferVCGeneration false

veil module Retry

enum Worker = { First, Second }
enum Phase = { Idle, Held, Prepared, Waiting, Done, Offline }
enum Key = { Absent, A, B }
macro "Epoch" : term => `(term|Fin 3)

immutable individual freshKey : Bool
immutable individual deduplicate : Bool
immutable individual allowSuccess : Bool
immutable individual mayDelay : Bool
immutable individual maySpin : Bool

-- The latest attempt identifies the lease. Epoch zero never owns one.
individual attempts : Epoch
individual leased : Bool
individual expired : Bool
individual intent : Key
individual paid : Bool
individual exhausted : Bool
individual crashed : Bool
individual lost : Bool

function phase : Worker → Phase
function ticket : Worker → Epoch
function captured : Worker → Key

-- One fixed account, payment and amount. Receipts survive both attempts.
function request : Epoch → Key
relation reply : Epoch → Bool
relation receipt : Key → Bool
individual commits : Nat

after_init {
  attempts := 0
  leased := false
  expired := false
  intent := Absent
  paid := false
  exhausted := false
  crashed := false
  lost := false
  phase X := Idle
  ticket X := 0
  captured X := Absent
  request E := Absent
  reply E := false
  receipt K := false
  commits := 0
}

-- Explicit time passing, or local work that never submits a request.
action Postpone {
  require mayDelay ∧ attempts ≠ 0 ∧ !paid ∧ !exhausted
  attempts := attempts
}

action RetryLocal (w : Worker) {
  require maySpin ∧ phase w = Prepared ∧ !paid
  phase w := Prepared
}

action Acquire (w : Worker) {
  require phase w = Idle ∧ !paid ∧ attempts < 2 ∧ (!leased ∨ expired)
  attempts := attempts + 1
  leased := true
  expired := false
  ticket w := attempts
  phase w := Held
}

action Prepare (w : Worker) {
  require phase w = Held ∧ leased ∧ !expired ∧ ticket w = attempts
  if intent = Absent then
    intent := A
    captured w := A
  else
    if freshKey then
      captured w := B
    else
      captured w := intent
  phase w := Prepared
}

action Send (w : Worker) {
  require phase w = Prepared
  request (ticket w) := captured w
  phase w := Waiting
}

action Commit (e : Epoch) {
  let key := request e
  require key ≠ Absent
  if !deduplicate ∨ !receipt key then
    commits := commits + 1
    receipt key := true
  request e := Absent
  reply e := true
}

action Lose (e : Epoch) {
  require reply e ∧ !lost
  reply e := false
  lost := true
}

action Expire {
  require leased ∧ !expired
  expired := true
}

action Crash (w : Worker) {
  require !crashed ∧ phase w ≠ Idle ∧ phase w ≠ Offline
  crashed := true
  phase w := Offline
  captured w := Absent
  ticket w := 0
}

action Restart (w : Worker) {
  require phase w = Offline
  phase w := Idle
}

action Acknowledge (e : Epoch) {
  require reply e
  reply e := false
  if allowSuccess ∧ leased ∧ !expired ∧ attempts = e ∧
      (∃ w, phase w = Waiting ∧ ticket w = e) then
    paid := true
  phase X := if phase X = Waiting ∧ ticket X = e then Done else phase X
}

action Timeout (w : Worker) {
  require phase w = Waiting
  phase w := Done
}

action Finish (w : Worker) {
  require phase w = Done ∨ (phase w = Held ∧ (expired ∨ !leased ∨ ticket w ≠ attempts))
  if ticket w = attempts then
    leased := false
    expired := false
  phase w := Idle
  ticket w := 0
  captured w := Absent
}

-- A crashed owner's lease can expire even if there is no worker to release it.
action Reap {
  require expired ∧ (∀ w, ticket w ≠ attempts)
  leased := false
  expired := false
}

action Exhaust {
  require !exhausted ∧ !paid ∧ !leased ∧ attempts = 2
  require (∀ w, phase w = Idle) ∧ (∀ e, request e = Absent ∧ !reply e)
  exhausted := true
}

safety [atMostOnce] commits ≤ 1
termination [finished] paid ∨ exhausted

#gen_spec
#gen_executable

end Retry
