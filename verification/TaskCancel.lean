import TaskCases
open TaskCases
namespace TaskCancel

set_option maxRecDepth 8192

theorem pendingOnly : ∀ state ∈ states,
    cancel state = some (.scalar .unit 0, state.map (fun b => if b = 0 then 4 else b)) := by
  decide +kernel

def observations := states.mapM (fun state => encode (cancel state))

end TaskCancel
