import Alunan
open Alunan.V3

example : Binary.eval 64 .u8 15 17 .mul = some (.scalar .u8 255) := by decide +kernel
example : Binary.eval 64 .u8 16 16 .mul = none := by decide +kernel
example : Binary.eval 32 .usize 65536 65536 .mul = none := by decide +kernel
example : Binary.eval 64 .u64 1 0 .div = none := by decide +kernel
example : Binary.eval 64 .u64 1 0 .rem = none := by decide +kernel

private def copyByte : Definition :=
  ⟨[.u8], .u8, [.u8, .u8], [⟨[⟨1, .copy 0⟩], .ret 0⟩]⟩

private def program (d : Definition) : Program := ⟨64, d, [], []⟩

example : (program copyByte).run 2 [.scalar .u8 255] =
    some (.returned (.scalar .u8 255) []) := by decide +kernel
example : (program copyByte).run 2 [.scalar .u8 256] = none := by decide +kernel
example : (program copyByte).run 2 [] = none := by decide +kernel
example : (program copyByte).run 2 [.scalar .u32 1] = none := by decide +kernel
example : (program copyByte).run 1 [.scalar .u8 7] =
    some (.running ⟨⟨0, 0, 1, [some (.scalar .u8 7), some (.scalar .u8 7)]⟩, [], [], []⟩) :=
  by decide +kernel

example : { program copyByte with bits := 8 }.wellFormed = false := by decide +kernel
example : (program { copyByte with locals := [.u8, .bool] }).wellFormed = false := by decide +kernel
example : (program { copyByte with blocks := [⟨[], .ret 2⟩] }).wellFormed = false := by decide +kernel
example : (program { copyByte with blocks := [⟨[], .ret 1⟩] }).run 1 [.scalar .u8 7] =
    some (.stuck []) := by decide +kernel
example : (program { copyByte with blocks := [⟨[⟨1, .take 0⟩], .ret 0⟩] }).run 2 [.scalar .u8 7] =
    some (.stuck []) := by decide +kernel

private def byteAt : Program :=
  ⟨32, ⟨[.bytes, .usize], .u8, [.bytes, .usize, .u8], [⟨[⟨2, .index 0 1⟩], .ret 2⟩]⟩, [], []⟩

example : byteAt.run 2 [.bytes [10], .scalar .usize 0] =
    some (.returned (.scalar .u8 10) []) := by decide +kernel
example : byteAt.run 2 [.bytes [10], .scalar .usize 1] = some (.stuck []) := by decide +kernel
example : byteAt.run 2 [.bytes [256], .scalar .usize 0] = none := by decide +kernel

private def argumentAt : Program :=
  program ⟨[.arguments, .usize], .bytes, [.arguments, .usize, .bytes], [⟨[⟨2, .index 0 1⟩], .ret 2⟩]⟩

example : argumentAt.run 2 [.arguments [[], [255]], .scalar .usize 1] =
    some (.returned (.bytes [255]) []) := by decide +kernel
example : argumentAt.run 2 [.arguments [[]], .scalar .usize 1] = some (.stuck []) := by decide +kernel
example : { byteAt with root := { byteAt.root with
    params := [.arguments, .usize], locals := [.arguments, .usize, .u8] } }.wellFormed = false :=
  by decide +kernel
example : { argumentAt with root := { argumentAt.root with
    blocks := [⟨[⟨2, .slice 0 1 1⟩], .ret 2⟩] } }.wellFormed = false := by decide +kernel

private def invoke (target : Target) (args : List Nat) : Program :=
  program {copyByte with blocks := [⟨[⟨1, .call target args⟩], .ret 1⟩]}

example : (invoke (.body 1) [0]).wellFormed = false := by decide +kernel
example : (invoke (.body 0) []).wellFormed = false := by decide +kernel
example : (invoke (.assumed 0) [0]).wellFormed = false := by decide +kernel

-- An error may cross success types. A success must never escape on that edge.
private def rethrow (family : Family) : Program :=
  program ⟨[.result .unit .write], .result .bool family, [.result .unit .write], [⟨[], .retError 0⟩]⟩

example : (rethrow .bounds).wellFormed = false := by decide +kernel
example : (rethrow .write).run 1 [.ok (.scalar .unit 0)] = some (.stuck []) := by decide +kernel
example : (rethrow .write).run 1 [.error .overflow] = none := by decide +kernel

private def model : Program :=
  { invoke (.assumed 0) [0] with assumptions := [⟨.function [97], [.u8], .u8⟩] }

example : model.run 2 [.scalar .u8 1] = none := by decide +kernel
example : model.run 2 [.scalar .u8 1] [.scalar .bool 1] = none := by decide +kernel
example : model.run 2 [.scalar .u8 1] [.scalar .u8 2] =
    some (.returned (.scalar .u8 2) [.assumed (.function [97]) [.scalar .u8 1] (.scalar .u8 2)]) := by decide +kernel

private def call : Call := ⟨.function [97], [.scalar .u8 1], .scalar .u8 2⟩

example : model.replay 2 [.scalar .u8 1] [{call with boundary := .operation [97]}] =
    some (.stuck []) := by decide +kernel
example : model.replay 2 [.scalar .u8 1] [{call with answer := .scalar .u8 256}] =
    some (.stuck []) := by decide +kernel
example : model.replay 2 [.scalar .u8 1] [call, call] =
    some (.stuck [.assumed call.boundary call.args call.answer]) := by decide +kernel

-- A success projection requires an actual Ok, even if the types agree.
private def project : Program :=
  program ⟨[.result .u8 .bounds], .u8, [.result .u8 .bounds, .u8], [⟨[⟨1, .payload 0⟩], .ret 1⟩]⟩

example : project.run 2 [.error .bounds] = some (.stuck []) := by decide +kernel
example : project.run 2 [.ok (.scalar .u8 9)] = some (.returned (.scalar .u8 9) []) := by decide +kernel

private def detect (test : Pattern) : Program :=
  program ⟨[.result .u8 .bounds], .bool, [.result .u8 .bounds, .bool],
    [⟨[⟨1, .isCase 0 test⟩], .ret 1⟩]⟩

example : (detect (.boolean true)).wellFormed = false := by decide +kernel
example : (detect (.write .Quota)).wellFormed = false := by decide +kernel
example : (detect .error).run 2 [.error .bounds] =
    some (.returned (.scalar .bool 1) []) := by decide +kernel

private def unwrap : Program :=
  program ⟨[.optionalByte], .u8, [.optionalByte, .u8], [⟨[⟨1, .payload 0⟩], .ret 1⟩]⟩

example : unwrap.run 2 [.optionalByte none] = some (.stuck []) := by decide +kernel
example : unwrap.run 2 [.optionalByte (some 256)] = none := by decide +kernel

private def declared : Program :=
  let t := Ty.result .bool (.declared [70] [[65], [66]])
  program ⟨[t], t, [t], [⟨[], .ret 0⟩]⟩

example : declared.run 1 [.error (.variant [70] [[65], [66]] 2)] = none := by decide +kernel
example : declared.run 1 [.error (.variant [71] [[65], [66]] 0)] = none := by decide +kernel
example : declared.run 1 [.error (.variant [70] [[66], [65]] 0)] = none := by decide +kernel

private def tagTest (op : Binary) (rhs : Ty) : Program :=
  let t := Ty.tag [70] [[65], [66]]
  program ⟨[t, rhs], .bool, [t, rhs, .bool], [⟨[⟨2, .binary op 0 1⟩], .ret 2⟩]⟩

example : (tagTest .eq (.tag [71] [[65], [66]])).wellFormed = false := by decide +kernel
example : (tagTest .ne (.tag [70] [[66], [65]])).wellFormed = false := by decide +kernel
example : (tagTest .lt (.tag [70] [[65], [66]])).wellFormed = false := by decide +kernel

example : (program ⟨[.array, .array], .unit, [.array, .array], [⟨[], .retUnit⟩]⟩).wellFormed =
    false := by decide +kernel
example : { program copyByte with assumptions := [⟨.function [97], [.array], .unit⟩] }.wellFormed =
    false := by decide +kernel

private def overlap : Program :=
  ⟨32, ⟨[.cell], .unit, [.cell, .cell, .cell, .unit],
    [⟨[⟨1, .borrow 0⟩, ⟨2, .borrow 0⟩, ⟨3, .call (.body 1) [1, 2]⟩], .retUnit⟩]⟩,
    [⟨[.cell, .cell], .unit, [.cell, .cell], [⟨[], .retUnit⟩]⟩], []⟩

example : overlap.run 8 [.cell 0] = some (.stuck []) := by decide +kernel
example : overlap.run 8 [.cell (2^32)] = none := by decide +kernel

private def duplicateCursorLoan : Program :=
  ⟨32, ⟨[.bytes, .usize], .unit, [.bytes, .usize, .cursor, .cursorRef, .cursorRef, .unit],
    [⟨[⟨2, .cursor 0 1⟩, ⟨3, .borrow 2⟩, ⟨4, .borrow 2⟩,
       ⟨5, .call (.body 1) [3, 4]⟩], .retUnit⟩]⟩,
    [⟨[.cursorRef, .cursorRef], .unit, [.cursorRef, .cursorRef], [⟨[], .retUnit⟩]⟩], []⟩

example : duplicateCursorLoan.run 8 [.bytes [97], .scalar .usize 0] = some (.stuck []) :=
  by decide +kernel

private def duplicateReborrow : Program :=
  {duplicateCursorLoan with root :=
    ⟨[.cursorRef], .unit, [.cursorRef, .cursorRef, .cursorRef, .unit],
      [⟨[⟨1, .borrow 0⟩, ⟨2, .borrow 0⟩, ⟨3, .call (.body 1) [1, 2]⟩], .retUnit⟩]⟩}

example : duplicateReborrow.run 8 [.cursor [97] 0] = some (.stuck []) := by decide +kernel
example : (program ⟨[.cursorRef], .unit, [.cursorRef, .cursorRef, .cursorRef],
    [⟨[⟨1, .borrow 0⟩, ⟨2, .borrow 1⟩], .retUnit⟩]⟩).wellFormed = false := by decide +kernel
example : (program ⟨[.cursor], .unit, [.cursor], [⟨[], .retUnit⟩]⟩).wellFormed = false :=
  by decide +kernel
example : (Value.cursor [256] 0).valid 32 .cursorRef = false := by decide +kernel
example : (Value.cursor [] (2^32)).valid 32 .cursorRef = false := by decide +kernel

private def unwrapBytes : Program :=
  program ⟨[.optionalBytes], .bytes, [.optionalBytes, .bytes], [⟨[⟨1, .payload 0⟩], .ret 1⟩]⟩

example : unwrapBytes.run 2 [.optionalBytes none] = some (.stuck []) := by decide +kernel
example : unwrapBytes.run 2 [.optionalBytes (some [])] = some (.returned (.bytes []) []) :=
  by decide +kernel
example : unwrapBytes.run 2 [.optionalBytes (some [256])] = none := by decide +kernel

private def flag (t : Ty) : Program :=
  program ⟨[.boolCell, t], .unit, [.boolCell, t, .unit], [⟨[⟨2, .storeField 0 1⟩], .retUnit⟩]⟩

example : (flag .bool).run 2 [.cell 2, .scalar .bool 0] = none := by decide +kernel
example : (flag .usize).wellFormed = false := by decide +kernel
example : (program ⟨[.boolCell], .usize, [.boolCell, .usize],
    [⟨[⟨1, .loadField 0⟩], .ret 1⟩]⟩).wellFormed = false := by decide +kernel
example : (program ⟨[.boolCell], .unit, [.boolCell, .cell],
    [⟨[⟨1, .borrow 0⟩], .retUnit⟩]⟩).wellFormed = false := by decide +kernel

-- Int has a signed range at the target's pointer width.
example : (Value.signed (-2147483649)).valid 32 .int = false := by decide +kernel
example : (Value.signed 2147483648).valid 32 .int = false := by decide +kernel
example : (Value.signed (-9223372036854775809)).valid 64 .int = false := by decide +kernel
example : (Value.signed 9223372036854775808).valid 64 .int = false := by decide +kernel
example : (Value.scalar .int 0).valid 64 .int = false := by decide +kernel
example : (Value.signed 0).valid 64 .usize = false := by decide +kernel

private def copyFailure (family : Family) : Program :=
  program ⟨[.result .u8 .bounds], .result .bool family, [.result .u8 .bounds, .result .bool family],
    [⟨[⟨1, .copyResult 0⟩], .ret 1⟩]⟩

example : (copyFailure .stream).wellFormed = false := by decide +kernel
example : (copyFailure .readBoundsMemory).run 2 [.ok (.scalar .u8 1)] =
    some (.stuck []) := by decide +kernel
