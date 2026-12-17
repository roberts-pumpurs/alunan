import Veil

set_option veil.deferVCGeneration false

veil module Fragments

enum Kind = { Idle, Text, Binary }

immutable individual corruptOnPing : Bool

-- The first fragment establishes the expected type even if its payload is empty.
individual expected : Kind
individual active : Kind
individual pinged : Bool
individual delivered : Kind

after_init {
  expected := Idle
  active := Idle
  pinged := false
  delivered := Idle
}

action StartText {
  require expected = Idle
  expected := Text
  active := Text
}

action StartBinary {
  require expected = Idle
  expected := Binary
  active := Binary
}

action Ping {
  require active ≠ Idle
  pinged := true
  if corruptOnPing then
    active := Binary
}

action Continue {
  require active ≠ Idle
  active := active
}

action Finish {
  require active ≠ Idle
  delivered := active
  active := Idle
}

safety [sameType] delivered = Idle ∨ delivered = expected
termination [finished] delivered ≠ Idle

#gen_spec
#gen_executable

end Fragments
