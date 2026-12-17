import TaskCases
open TaskCases
namespace TaskFinish

set_option maxRecDepth 8192

def calls (state : List Nat) :=
  (List.range (state.length + 1)).flatMap fun task => [(task, 0), (task, 1)]

-- A missing slot and a non-running slot both leave every byte untouched.
theorem runningOnly : ∀ state ∈ states, ∀ call ∈ calls state,
    let (task, outcome) := call
    finish state task outcome =
      if state[task]? = some 1 then
        some (.scalar .bool 1, state.set task (if outcome = 0 then 2 else 3))
      else some (.scalar .bool 0, state) := by
  decide +kernel

theorem invalidOutcome : finish [1] 0 2 = none := by decide +kernel

def observations := states.mapM fun state =>
  (calls state).mapM fun (task, outcome) => encode (finish state task outcome)

end TaskFinish
