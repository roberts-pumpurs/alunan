module
public import AlunanBridge.Types
@[expose] public section
open Aeneas Aeneas.Std
-- Each application chooses a memory interpretation for this call.
-- A global instance would fix the answer for every caller.
class RawParts where
  read : ConstRawPtr Std.U8 → Std.Usize → Result (Slice Std.U8)

def core.slice.raw.from_raw_parts [r : RawParts] := r.read
