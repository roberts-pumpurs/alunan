import Alunan
open Alunan.V3

namespace HostTrace

-- Both runtime probes identify a released pointer by its allocation request.
private def release : Option Alunan.V3.Buffer → String
  | none => ""
  | some b => s!" free {b.request} {b.bytes}"

def render : Event → String
  | .input n (.bytes data) => s!" read {n} {data}"
  | .input n (.error .Cancelled) => s!" read {n} Cancelled"
  | .output data (some .BrokenPipe) => s!" write {data} BrokenPipe"
  | .output data none => s!" write {data}"
  | .growth n ok old => s!" alloc {n}" ++ (if ok then "" else " failed") ++ release old
  | .cleanup old => release old
  | _ => " unexpected event"

end HostTrace
