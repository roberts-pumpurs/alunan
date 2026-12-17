import MachineRoot
import Occurrence

open Alunan.V3 Subject Subject.MachineView
namespace MachineChecks

private def input := [Value.bytes [97], .bytes [97], .scalar .bool 0]
private def edges := ((machine 128 input []).map Prod.fst).getD []

-- Equal payloads, different request sites. Keep the two replies in order.
private def observed := edges.flatMap Edge.events

theorem duplicate :
    (match observed with
    | [.request a xs, .reply b v, .request c ys, .reply d w] =>
      decide (a = b ∧ c = d ∧ a ≠ c ∧ xs = [.bytes [97]] ∧ xs = ys ∧ v = w)
    | _ => false) = true := by decide +kernel

theorem requestOrigins :
    (edges.all fun e => match e.events with
      | [.request s _] => decide (e.origin = (s.caller, s.block, s.offset))
      | _ => true) = true := by decide +kernel

-- The broken handler never reaches its second write. It must still be reviewed.
theorem ambiguous :
    let op := (Occurrence.site true).operation
    (candidates program op).length = 4 ∧
    select program 1 op = none ∧ select program 2 op = none := by decide +kernel

theorem suspended :
    (match machine 1 input [] with
    | some ([_], .running _) => true
    | _ => false) = true := by decide +kernel

private def single (params : List Ty) (result : Ty) (op : Op) : Program :=
  let dest := params.length
  ⟨32, ⟨params, result, params ++ [result], [⟨[⟨dest, op⟩], .ret dest⟩]⟩, [], []⟩

private def pair := Ty.wordPair [83]
private def lookupResult := Ty.result pair (.numbered [76] [[69], [73]] 1)
private def lookupError (index : Nat) (payload : Option Nat) :=
  Value.error (.numbered [76] [[69], [73]] 1 index payload)

example : (single [.usize, .usize] pair (.wordPair 0 1)).run 2 [.scalar .usize 3, .scalar .usize 8] =
    some (.returned (.wordPair [83] 3 8) []) := by decide +kernel
example : (single [pair] .usize (.wordField 0 1)).run 2 [.wordPair [83] 3 8] =
    some (.returned (.scalar .usize 8) []) := by decide +kernel
example : (single [pair] .usize (.wordField 0 2)).wellFormed = false := by decide +kernel
example : (Value.wordPair [84] 3 8).valid 32 pair = false := by decide +kernel
example : (Value.wordPair [83] 3 (2^32)).valid 32 pair = false := by decide +kernel

-- A zero payload and an absent payload have different constructors.
example : (single [] lookupResult (.variantCtor 0 [])).run 2 [] =
    some (.returned (lookupError 0 none) []) := by decide +kernel
example : (single [.usize] lookupResult (.variantCtor 1 [0])).run 2 [.scalar .usize 0] =
    some (.returned (lookupError 1 (some 0)) []) := by decide +kernel
example : (single [.usize] lookupResult (.variantCtor 0 [0])).wellFormed = false := by decide +kernel
example : (single [] lookupResult (.variantCtor 1 [])).wellFormed = false := by decide +kernel
example : (single [lookupResult] .bool (.isCase 0 (.variant 2))).wellFormed = false := by decide +kernel
example : (single [lookupResult] .bool (.isCase 0 (.variant 0))).run 2 [.ok (.wordPair [83] 3 8)] =
    some (.returned (.scalar .bool 0) []) := by decide +kernel
example : (single [lookupResult] .usize (.unwrapField 0 0)).run 2 [lookupError 0 none] =
    some (.stuck []) := by decide +kernel
example : (single [lookupResult] .usize (.unwrapField 0 0)).run 2 [lookupError 1 (some 7)] =
    some (.returned (.scalar .usize 7) []) := by decide +kernel
example : (lookupError 0 (some 0)).valid 32 lookupResult = false := by decide +kernel
example : (lookupError 1 none).valid 32 lookupResult = false := by decide +kernel
example : (lookupError 1 (some (2^32))).valid 32 lookupResult = false := by decide +kernel

private def launch := Ty.cause (.numbered [76] [[83], [87], [68]] 0)
private def start := Value.error (.numbered [76] [[83], [87], [68]] 0 0 (some 3))

example : (single [launch] (.result launch .bounds) (.ok 0)).run 2 [start] =
    some (.returned (.ok start) []) := by decide +kernel
example : (single [launch] .bool (.isCase 0 (.variant 0))).run 2 [start] =
    some (.returned (.scalar .bool 1) []) := by decide +kernel
example : (single [launch] .bool (.isCase 0 .error)).wellFormed = false := by decide +kernel
example : (single [] (.cause (.numbered [76] [[83]] 1)) (.variantCtor 0 [])).wellFormed =
    false := by decide +kernel

private def locatedResult := Ty.result .usize (.located [71] [[65]] [80] [[77], [73]])
private def problem := Ty.tag [80] [[77], [73]]

example : (single [.usize, problem] locatedResult (.variantCtor 0 [0, 1])).run 2
    [.scalar .usize 7, .scalar problem 1] =
    some (.returned (.error (.located [71] [[65]] [80] [[77], [73]] 7 1)) []) := by decide +kernel
example : (single [.usize, .tag [80] [[73], [77]]] locatedResult (.variantCtor 0 [0, 1])).wellFormed =
    false := by decide +kernel
example : (single [locatedResult] problem (.unwrapField 0 1)).run 2
    [.error (.located [71] [[65]] [80] [[77], [73]] 7 1)] =
    some (.returned (.scalar problem 1) []) := by decide +kernel
example : (Value.error (.located [71] [[65]] [80] [[77], [73]] 7 2)).valid 32 locatedResult =
    false := by decide +kernel

end MachineChecks
