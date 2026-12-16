import Alunan
open Alunan.V1

private def copyByte : Program :=
  ⟨64, [.u8], .u8, [.u8, .u8], [⟨[⟨1, .copy 0⟩], .ret 0⟩]⟩

example : copyByte.run 2 [.scalar .u8 255] = some (.returned (.scalar .u8 255)) := by decide +kernel
example : copyByte.run 2 [.scalar .u8 256] = none := by decide +kernel
example : copyByte.run 2 [] = none := by decide +kernel
example : copyByte.run 2 [.scalar .u32 1] = none := by decide +kernel
example : copyByte.run 1 [.scalar .u8 7] =
    some (.running ⟨0, 1, [some (.scalar .u8 7), some (.scalar .u8 7)]⟩) := by decide +kernel

example : { copyByte with bits := 8 }.wellFormed = false := by decide +kernel
example : { copyByte with locals := [.u8, .bool] }.wellFormed = false := by decide +kernel
example : { copyByte with blocks := [⟨[], .ret 2⟩] }.wellFormed = false := by decide +kernel
example : { copyByte with blocks := [⟨[], .ret 1⟩] }.run 1 [.scalar .u8 7] =
    some .stuck := by decide +kernel
example : { copyByte with blocks := [⟨[⟨1, .take 0⟩], .ret 0⟩] }.run 2 [.scalar .u8 7] =
    some .stuck := by decide +kernel

private def byteAt : Program :=
  ⟨32, [.bytes, .usize], .u8, [.bytes, .usize, .u8], [⟨[⟨2, .index 0 1⟩], .ret 2⟩]⟩

example : byteAt.run 2 [.bytes [10], .scalar .usize 0] =
    some (.returned (.scalar .u8 10)) := by decide +kernel
example : byteAt.run 2 [.bytes [10], .scalar .usize 1] = some .stuck := by decide +kernel
example : byteAt.run 2 [.bytes [256], .scalar .usize 0] = none := by decide +kernel
