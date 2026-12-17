import Alunan
open Alunan.V3

namespace SplitSpec

private def input : List Nat := "abc\nd".toList.map Char.toNat
private def readSite : Site := ⟨1, 2, 2, "Input.read".toList.map Char.toNat, 2⟩
private def lineSite (block : Nat) : Site := ⟨1, block, 3, "Output.line".toList.map Char.toNat, 3⟩

private def read (before : List Nat) (reply : Value) : List Event :=
  [.request readSite [.bytes before], .reply readSite reply]

private def write (block : Nat) (line : List Nat) : List Event :=
  [.request (lineSite block) [.bytes line], .reply (lineSite block) (.ok (.scalar .unit 0))]

-- Split the whole input once, independently of the read positions.
def expected (cut : Nat) (cancel : Bool) : State :=
  let lines := input.splitOn 10
  let complete := lines.dropLast.flatMap (write 16)
  let suffixLines := if cancel then [] else (lines.getLast?).toList.flatMap (write 8)
  let empty := List.replicate 5 0
  let n := if cut == 0 then input.length else cut
  let first := input.take n ++ empty.drop n
  let rest := input.drop n
  let last := rest ++ first.drop rest.length
  let ok := fun k => Value.ok (.scalar .usize k)
  let terminal := if cancel then Value.error (.read .Cancelled) else ok 0
  let beforeNewline := !(input.take n).contains 10
  let chunks := read empty (ok n) ++
    (if beforeNewline then [] else complete) ++
    (if rest.isEmpty then [] else read first (ok rest.length)) ++
    (if beforeNewline then complete else [])
  .returned (.scalar .u8 (if cancel then 1 else 0)) (chunks ++ read last terminal ++ suffixLines)

end SplitSpec
