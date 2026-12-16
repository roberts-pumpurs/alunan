-- Semantics v1. All indices are zero based. One step executes an instruction or an exit.
namespace Alunan.V1

inductive Ty where
  | bool | u8 | u32 | u64 | usize | bytes
  deriving BEq, DecidableEq

def Ty.limit (bits : Nat) : Ty → Nat
  | .bool => 2
  | .u8 => 256
  | .u32 => 2^32
  | .u64 => 2^64
  | .usize => 2^bits
  | .bytes => 0

def Ty.unsigned : Ty → Bool
  | .bool | .bytes => false
  | _ => true

inductive Value where
  | scalar (ty : Ty) (n : Nat)
  | bytes (data : List Nat)
  deriving DecidableEq

def Value.valid (bits : Nat) (expected : Ty) : Value → Bool
  | .scalar t n => expected == t && n < t.limit bits
  | .bytes xs => expected == .bytes && xs.length < 2^bits && xs.all (· < 256)

inductive Binary where
  | eq | ne | lt | le | gt | ge | add | sub | wrappingAdd

inductive Op where
  | constant (n : Nat)
  | bytes (xs : List Nat)
  | copy (src : Nat)
  | take (src : Nat)
  | neg (src : Nat)
  | len (src : Nat)
  | index (src i : Nat)
  | binary (op : Binary) (lhs rhs : Nat)

structure Instruction where
  dest : Nat
  op : Op

inductive Exit where
  | ret (src : Nat)
  | jump (target : Nat)
  | branch (test yes no : Nat)

structure Block where
  code : List Instruction
  exit : Exit

structure Program where
  bits : Nat
  params : List Ty
  result : Ty
  locals : List Ty
  blocks : List Block

def Instruction.valid (p : Program) (i : Instruction) : Bool := Id.run do
  let some t := p.locals[i.dest]? | return false
  let has := fun n ty => p.locals[n]? == some ty
  return match i.op with
    | .constant n => n < t.limit p.bits
    | .bytes xs => (Value.bytes xs).valid p.bits t
    | .copy x | .take x => has x t
    | .neg x => t == .bool && has x .bool
    | .len x => t == .usize && has x .bytes
    | .index x k => t == .u8 && has x .bytes && has k .usize
    | .binary op x y =>
      match p.locals[x]? with
      | none => false
      | some a => has y a && match op with
        | .eq | .ne => a != .bytes && t == .bool
        | .lt | .gt | .le | .ge => a.unsigned && t == .bool
        | .add | .sub | .wrappingAdd => a.unsigned && t == a

def Exit.valid (p : Program) : Exit → Bool
  | .ret x => p.locals[x]? == some p.result
  | .jump b => b < p.blocks.length
  | .branch x y n =>
    p.locals[x]? == some .bool && y < p.blocks.length && n < p.blocks.length

def Program.wellFormed (p : Program) : Bool :=
  (p.bits == 32 || p.bits == 64) && p.locals.take p.params.length == p.params &&
    !p.blocks.isEmpty && p.blocks.all fun b =>
      b.exit.valid p && b.code.all (Instruction.valid p)

structure Frame where
  block : Nat
  offset : Nat
  slots : List (Option Value)
  deriving DecidableEq

def Frame.read (f : Frame) (i : Nat) : Option Value := f.slots[i]?.join

def Program.entry (p : Program) (args : List Value) : Option Frame := do
  guard (args.length == p.params.length)
  guard ((p.params.zip args).all fun (ty, v) => v.valid p.bits ty)
  return ⟨0, 0, args.map some ++ List.replicate (p.locals.length - args.length) none⟩

private def boolean (b : Bool) : Value := .scalar .bool (if b then 1 else 0)

def Binary.eval (bits : Nat) (ty : Ty) (x y : Nat) : Binary → Option Value
  | .eq => some (boolean (x == y))
  | .ne => some (boolean (x != y))
  | .lt => some (boolean (x < y))
  | .le => some (boolean (x ≤ y))
  | .gt => some (boolean (x > y))
  | .ge => some (boolean (x ≥ y))
  | .add => if x + y < ty.limit bits then some (.scalar ty (x + y)) else none
  | .sub => if y ≤ x then some (.scalar ty (x - y)) else none
  | .wrappingAdd => some (.scalar ty ((x + y) % ty.limit bits))

private def evaluate (p : Program) (f : Frame) (ty : Ty) : Op → Option Value
  | .constant n => some (.scalar ty n)
  | .bytes xs => some (.bytes xs)
  | .copy x | .take x => f.read x
  | .neg x => do
    let .scalar .bool n ← f.read x | none
    return boolean (n == 0)
  | .len x => do
    let .bytes xs ← f.read x | none
    return .scalar .usize xs.length
  | .index x k => do
    let .bytes xs ← f.read x | none
    let .scalar .usize i ← f.read k | none
    return .scalar .u8 (← xs[i]?)
  | .binary op a b => do
    let .scalar t x ← f.read a | none
    let .scalar _ y ← f.read b | none
    op.eval p.bits t x y

inductive State where
  | running (frame : Frame)
  | returned (v : Value)
  | stuck
  deriving DecidableEq

private def advance (p : Program) (f : Frame) : Option State := do
  let block ← p.blocks[f.block]?
  if let some i := block.code[f.offset]? then
    let value ← evaluate p f (← p.locals[i.dest]?) i.op
    let slots := match i.op with
      | .take x => f.slots.set x none
      | _ => f.slots
    return .running ⟨f.block, f.offset + 1, slots.set i.dest (some value)⟩
  guard (f.offset == block.code.length)
  match block.exit with
  | .ret x => return .returned (← f.read x)
  | .jump b => return .running ⟨b, 0, f.slots⟩
  | .branch test yes no =>
    let .scalar .bool n ← f.read test | none
    return .running ⟨if n == 1 then yes else no, 0, f.slots⟩

def step (p : Program) (f : Frame) : State := (advance p f).getD .stuck

inductive Steps (p : Program) : State → State → Prop where
  | refl (s) : Steps p s s
  | next (f s) : Steps p (step p f) s → Steps p (.running f) s

def Diverges (p : Program) (start : Frame) : Prop :=
  ∃ path : Nat → Frame, path 0 = start ∧ ∀ n, step p (path n) = .running (path (n+1))

-- A running state at the fuel limit records where exploration stopped.
def explore (p : Program) : Nat → State → State
  | n+1, .running f => explore p n (step p f)
  | _, s => s

theorem explore_steps (p : Program) (fuel : Nat) (s : State) :
    Steps p s (explore p fuel s) := by
  induction fuel generalizing s with
  | zero => exact .refl _
  | succ n ih =>
    cases s with
    | running f => exact .next f _ (ih _)
    | returned _ | stuck => exact .refl _

def Program.run (p : Program) (fuel : Nat) (args : List Value) : Option State := do
  guard p.wellFormed
  return explore p fuel (.running (← p.entry args))

end Alunan.V1
