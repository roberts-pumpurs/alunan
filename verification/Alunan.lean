-- Semantics v3. A blocked write stays at its instruction until the provider wakes it.
namespace Alunan.V3

inductive Family where
  | read | write | writeFailure | overflow | bounds | memory | stream | readBoundsMemory
  | declared (name : List Nat) (variants : List (List Nat))
  | numbered (name : List Nat) (variants : List (List Nat)) (payloadIndex : Nat)
  | located (name : List Nat) (variants : List (List Nat))
      (problemName : List Nat) (problems : List (List Nat))
  deriving BEq, DecidableEq

def Family.includes (target source : Family) : Bool :=
  source == target || match target with
    | .stream => source == .read || source == .write || source == .memory
    | .readBoundsMemory => source == .read || source == .bounds || source == .memory
    | _ => false

private def Family.supportsCause : Family → Bool
  | .numbered .. | .located .. => true
  | _ => false

private def Family.valid : Family → Bool
  | .numbered _ variants payloadIndex => payloadIndex < variants.length
  | .located _ variants _ problems => variants.length == 1 && !problems.isEmpty
  | _ => true

inductive ReadError where
  | Failed | LineTooLong | WouldBlock | Denied | Encoding | BindingError
  | Interrupted | TimedOut | Reset | NotConnected | Cancelled
  deriving DecidableEq

inductive WriteError where
  | BrokenPipe | Full | WriteZero | Quota | WouldBlock | Denied | Encoding
  | Interrupted | TimedOut | Reset | NotConnected | Cancelled | BindingError | Closed
  deriving DecidableEq

inductive Fault where
  | read (cause : ReadError)
  | write (cause : WriteError)
  | uncertain (confirmed : Nat) (cause : WriteError)
  | writeZero (confirmed : Nat)
  | overflow | bounds | memory
  | variant (name : List Nat) (variants : List (List Nat)) (index : Nat)
  | numbered (name : List Nat) (variants : List (List Nat)) (payloadIndex index : Nat) (payload : Option Nat)
  | located (name : List Nat) (variants : List (List Nat))
      (problemName : List Nat) (problems : List (List Nat)) (offset problem : Nat)
  deriving DecidableEq

def Fault.family : Fault → Family
  | .read _ => .read
  | .write _ => .write
  | .uncertain .. | .writeZero _ => .writeFailure
  | .overflow => .overflow
  | .bounds => .bounds
  | .memory => .memory
  | .variant name variants _ => .declared name variants
  | .numbered name variants payloadIndex .. => .numbered name variants payloadIndex
  | .located name variants problemName problems .. => .located name variants problemName problems

private def Fault.valid (bits : Nat) (e : Fault) : Bool :=
  e.family.valid && match e with
  | .uncertain n _ | .writeZero n => n < 2^bits
  | .variant _ variants index => index < variants.length
  | .numbered _ variants payloadIndex index payload =>
    index < variants.length && payload.isSome == (index == payloadIndex) && payload.all (· < 2^bits)
  | .located _ _ _ problems offset problem => offset < 2^bits && problem < problems.length
  | _ => true

inductive Ty where
  | bool | int | u8 | u32 | u64 | usize | bytes | arguments | array | unit | allocator | buffer
  | writeError | optionalByte | optionalBytes | cell | boolCell | cursor | cursorRef
  | tag (name : List Nat) (variants : List (List Nat))
  | wordPair (name : List Nat)
  | cause (family : Family)
  | result (ok : Ty) (err : Family)
  | capture (localType : Ty)
  deriving BEq, DecidableEq

def Ty.limit (bits : Nat) : Ty → Nat
  | .unit => 1
  | .bool => 2
  | .u8 => 256
  | .u32 => 2^32
  | .u64 => 2^64
  | .usize => 2^bits
  | .tag _ variants => variants.length
  | .wordPair _ | .cause _
  | .int | .arguments | .optionalByte | .optionalBytes | .cursor | .cursorRef
  | .cell | .boolCell | .writeError | .bytes | .array | .allocator | .buffer | .result .. | .capture .. => 0

@[simp] private def Ty.cellField : Ty → Option Ty
  | .cell => some .usize
  | .boolCell => some .bool
  | _ => none

private def Ty.isCell (t : Ty) := t.cellField.isSome || t == .cursorRef

def Ty.unsigned : Ty → Bool
  | .u8 | .u32 | .u64 | .usize => true
  | _ => false

-- Request numbers distinguish successive blocks of the same size.
structure Buffer where
  request : Nat
  capacity : Nat
  bytes : List Nat
  deriving DecidableEq

def Buffer.live (b : Buffer) := if b.capacity == 0 then none else some b

inductive Value where
  | allocator
  | buffer (data : Buffer)
  | optionalByte (byte : Option Nat)
  | optionalBytes (data : Option (List Nat))
  | cursor (data : List Nat) (offset : Nat)
  | cell (value : Nat)
  | cellRef (owner : Nat)
  | signed (n : Int)
  | scalar (ty : Ty) (n : Nat)
  | wordPair (name : List Nat) (first second : Nat)
  | bytes (data : List Nat)
  | arguments (items : List (List Nat))
  | view (owner first past : Nat)
  | waitingWrite
  | ok (payload : Value)
  | error (cause : Fault)
  deriving DecidableEq

@[simp] private def validBytes (bits : Nat) (expected : Ty) (xs : List Nat) :=
  (expected == .bytes || expected == .array) && xs.length < 2^bits && xs.all (· < 256)

def Value.valid (bits : Nat) (expected : Ty) : Value → Bool
  | .allocator => expected == .allocator
  | .buffer .. | .view .. | .waitingWrite | .cellRef _ => false
  | .cursor xs n => expected == .cursorRef && validBytes bits .bytes xs && n < 2^bits
  | .optionalBytes xs => expected == .optionalBytes && xs.all (validBytes bits .bytes)
  | .cell n => expected.cellField.any (fun t => n < t.limit bits)
  | .optionalByte b => expected == .optionalByte && b.all (· < 256)
  | .signed n =>
    let sign : Int := 2^(bits - 1)
    expected == .int && -sign ≤ n && n < sign
  | .scalar t n => expected == t && n < t.limit bits
  | .wordPair name a b => expected == .wordPair name && a < 2^bits && b < 2^bits
  | .bytes xs => validBytes bits expected xs
  | .arguments xs => expected == .arguments && xs.length < 2^bits && xs.all (validBytes bits .bytes)
  | .ok v => match expected with
    | .result t _ => v.valid bits t
    | _ => false
  | .error e => match expected with
    | .writeError => e.family == .write
    | .cause family => family.supportsCause && family == e.family && e.valid bits
    | .result _ family => family.includes e.family && e.valid bits
    | _ => false

inductive Binary where
  | eq | ne | lt | le | gt | ge | add | sub | mul | div | rem | wrappingAdd | checkedAdd

-- Both kinds of substitution are visible in the graph and in the trace.
inductive Boundary where
  | function (name : List Nat)
  | operation (name : List Nat)
  deriving DecidableEq

structure Assumption where
  boundary : Boundary
  params : List Ty
  result : Ty
  deriving DecidableEq

inductive ReplyContract where
  | plain
  | readCount
  | writeCount

inductive Target where
  | body (index : Nat)
  | handler (operation : List Nat) (index : Nat) (contract : ReplyContract := .plain)
  | assumed (index : Nat)

inductive Pattern where
  | ok
  | boolean (value : Bool)
  | error
  | bounds
  | read (cause : ReadError)
  | write (cause : WriteError)
  | variant (index : Nat)

private def Ty.variantFamily : Ty → Option Family
  | .cause f | .result _ f => some f
  | _ => none

-- Only one variant carries fields. A projection still needs to check
-- that the value at this instruction actually holds that variant.
private def Family.payloadFields : Family → List Ty
  | .numbered .. => [.usize]
  | .located _ _ name problems => [.usize, .tag name problems]
  | _ => []

private def Family.variantFields (family : Family) (index : Nat) : Option (List Ty) := do
  guard family.valid
  match family with
  | .numbered _ variants payloadIndex =>
    guard (index < variants.length)
    return if index == payloadIndex then family.payloadFields else []
  | .located .. =>
    guard (index == 0)
    return family.payloadFields
  | _ => none

def Pattern.accepts (test : Pattern) (payload : Ty) (family : Family) : Bool :=
  match test with
  | .ok | .error => true
  | .boolean _ => payload == .bool
  | .bounds => family.includes .bounds
  | .read _ => family.includes .read
  | .write _ => family.includes .write
  | .variant index => (family.variantFields index).isSome

inductive Op where
  | constant (n : Nat)
  | signed (n : Int)
  | bytes (xs : List Nat)
  | cursor (data offset : Nat)
  | cursorData (src : Nat)
  | cursorOffset (src : Nat)
  | setOffset (dst src : Nat)
  | borrow (src : Nat)
  | loadField (src : Nat)
  | storeField (dst src : Nat)
  | wordPair (first second : Nat)
  | wordField (src fieldIndex : Nat)
  | variantCtor (variantIndex : Nat) (args : List Nat)
  | unwrapField (src fieldIndex : Nat)
  | someByte (src : Nat)
  | noByte
  | someBytes (src : Nat)
  | noBytes
  | isSome (src : Nat)
  | copy (src : Nat)
  | copyResult (src : Nat)
  | take (src : Nat)
  | neg (src : Nat)
  | len (src : Nat)
  | stdin (into : Nat)
  | stdout (bytes : Nat)
  | writePrefix (bytes : Nat)
  | writeWhenReady (bytes : Nat)
  | writeCause (result : Nat)
  | uncertain (confirmed cause : Nat)
  | writeZero (confirmed : Nat)
  | emptyBuffer
  | bufferView (src : Nat)
  | clear (dst : Nat)
  | grow (dst bytes allocator : Nat)
  | free (src allocator : Nat)
  | fill (byte size : Nat)
  | copyArray (src size : Nat)
  | storeByte (dst i byte : Nat)
  | slice (src first past : Nat)
  | index (src i : Nat)
  | getByte (src i : Nat)
  | binary (op : Binary) (lhs rhs : Nat)
  | ok (src : Nat)
  | isCase (src : Nat) (test : Pattern)
  | payload (src : Nat)
  | error (cause : Fault)
  | call (target : Target) (args : List Nat)

structure Instruction where
  dest : Nat
  op : Op

inductive Exit where
  | ret (src : Nat)
  | retUnit
  | retError (src : Nat)
  | jump (target : Nat)
  | branch (test yes no : Nat)
  | propagate (src dest success failure : Nat)

structure Block where
  code : List Instruction
  exit : Exit

structure Definition where
  params : List Ty
  result : Ty
  locals : List Ty
  blocks : List Block

structure Program where
  bits : Nat
  root : Definition
  helpers : List Definition
  assumptions : List Assumption

def Program.lookup (p : Program) (i : Nat) := (p.root :: p.helpers)[i]?

-- Captures precede the declared parameters. They are private to the
-- installation, even when a helper forwards them to another call.
private def Ty.isCapture : Ty → Bool
  | .capture _ => true
  | _ => false

private def Ty.localType : Ty → Ty
  | .capture t => t
  | t => t

private def Ty.loan (ty : Ty) := ty == .array || ty.isCell || ty.isCapture

def Target.signature (p : Program) : Target → Option (List Ty × Ty)
  | .body i | .handler _ i .plain => (p.lookup i).map fun d => (d.params, d.result)
  | .handler _ i .readCount => do
    let d ← p.lookup i
    guard (d.params.dropWhile Ty.isCapture == [.array] && d.result == .result .usize .read)
    return (d.params, d.result)
  | .handler _ i .writeCount => do
    let d ← p.lookup i
    guard (d.params.dropWhile Ty.isCapture == [.bytes] && d.result == .result .usize .write)
    return (d.params, d.result)
  | .assumed i => p.assumptions[i]?.map fun a => (a.params, a.result)

-- Keep the formal type to distinguish a captured array from the read destination.
private structure Loan where
  ty : Ty
  param : Nat
  slot : Nat

private def loans (params : List Ty) (args : List Nat) : List Loan :=
  (params.zipIdx.zip args).filterMap fun ((ty, param), slot) =>
    if ty.loan then some ⟨ty, param, slot⟩ else none

private def distinctLoans (target : Target) (params : List Ty) (args : List Nat) : Bool :=
  let slots := (loans params args).map Loan.slot
  match target with
  | .body _ | .handler .. => decide slots.Nodup
  | .assumed _ => slots.isEmpty

def Instruction.valid (p : Program) (d : Definition) (i : Instruction) : Bool := Id.run do
  let some t := d.locals[i.dest]? | return false
  let has := fun n ty => d.locals[n]? == some ty
  let cursor := fun n => has n .cursor || has n .cursorRef
  let readable := fun n => has n .bytes || has n .array
  return match i.op with
    | .constant n => n < t.limit p.bits
    | .signed n => (Value.signed n).valid p.bits t
    | .bytes xs => t == .bytes && (Value.bytes xs).valid p.bits t
    | .stdin x => t == .result .usize .read && has x .array
    | .stdout x => t == .result .unit .write && has x .bytes
    | .writePrefix x | .writeWhenReady x => t == .result .usize .write && has x .bytes
    | .writeCause x => match d.locals[x]? with
      | some (.result _ .write) => t == .writeError
      | _ => false
    | .uncertain n e => t == .result .unit .writeFailure && has n .usize && has e .writeError
    | .writeZero n => t == .result .unit .writeFailure && has n .usize
    | .emptyBuffer => t == .buffer
    | .bufferView x => t == .bytes && has x .buffer
    | .clear x => t == .unit && has x .buffer
    | .grow x y a => t == .result .unit .memory && has x .buffer && has y .bytes && has a .allocator
    | .free x a => t == .unit && has x .buffer && has a .allocator
    | .fill b n => t == .array && i.dest ≥ d.params.length && b < 256 && n < 2^p.bits
    | .copyArray x n => t == .array && i.dest ≥ d.params.length && has x .array && n < 2^p.bits
    | .storeByte x k b => t == .unit && has x .array && has k .usize && has b .u8
    | .slice x a b =>
      ((t == .bytes && readable x) || (t == .array && has x .array && i.dest ≥ d.params.length)) &&
        has a .usize && has b .usize
    | .cursor x n => t == .cursor && has x .bytes && has n .usize
    | .cursorData x => t == .bytes && cursor x
    | .cursorOffset x => t == .usize && cursor x
    | .setOffset x n => t == .unit && cursor x && has n .usize
    | .borrow x => i.dest ≥ d.params.length &&
      ((t == .cursorRef && has x .cursor) || (t.isCell && d.params[x]? == some t))
    | .loadField x => (d.locals[x]?.bind Ty.cellField) == some t
    | .storeField x v => t == .unit && (d.locals[x]?.bind Ty.cellField).any (has v)
    | .wordPair a b => (t matches .wordPair _) && has a .usize && has b .usize
    | .wordField x k => (d.locals[x]? matches some (.wordPair _)) && k < 2 && t == .usize
    | .variantCtor index args =>
      (t.variantFamily.bind (·.variantFields index)).any fun fields =>
        args.map (fun x => d.locals[x]?) == fields.map some
    | .unwrapField x k =>
      (d.locals[x]?.bind Ty.variantFamily).any fun family => family.payloadFields[k]? == some t
    | .someByte x => t == .optionalByte && has x .u8
    | .noByte => t == .optionalByte
    | .someBytes x => t == .optionalBytes && has x .bytes
    | .noBytes => t == .optionalBytes
    | .isSome x => t == .bool && (has x .optionalByte || has x .optionalBytes)
    | .copyResult x => match d.locals[x]?, t with
      | some (.result _ a), .result _ b => b.includes a
      | _, _ => false
    | .copy x | .take x => !t.isCell && t != .cursor && t != .array && t != .buffer && t != .allocator && has x t
    | .neg x => t == .bool && has x .bool
    | .len x => t == .usize && (readable x || has x .arguments)
    | .index x k => has k .usize &&
      ((t == .u8 && readable x) || (t == .bytes && has x .arguments))
    | .getByte x k => t == .result .u8 .bounds && readable x && has k .usize
    | .ok x => match t with
      | .result ok _ => has x ok
      | _ => false
    | .isCase x test => match d.locals[x]? with
      | some (.result payload family) => t == .bool && test.accepts payload family
      | some (.cause family) => t == .bool && match test with
        | .variant index => (family.variantFields index).isSome
        | _ => false
      | _ => false
    | .payload x => match d.locals[x]? with
      | some (.result payload _) => t == payload
      | some .optionalByte => t == .u8
      | some .optionalBytes => t == .bytes
      | _ => false
    | .error e => (Value.error e).valid p.bits t
    | .call target args => match target.signature p with
      | some (params, result) =>
        t == result && args.map (fun x => d.locals[x]?) == params.map (fun t => some t.localType) &&
          distinctLoans target params args
      | none => false
    | .binary op x y =>
      match d.locals[x]? with
      | none => false
      | some a => has y a && match op with
        | .eq | .ne => (a.unsigned || a == .bool || (a matches .tag ..)) && t == .bool
        | .lt | .gt | .le | .ge => a.unsigned && t == .bool
        | .add | .sub | .mul | .div | .rem | .wrappingAdd => a.unsigned && t == a
        | .checkedAdd => a.unsigned && t == .result a .overflow

def Exit.valid (d : Definition) : Exit → Bool
  | .ret x => d.locals[x]? == some d.result
  | .retUnit => d.result == .unit
  | .retError x => match d.locals[x]?, d.result with
    | some (.result _ a), .result _ b => b.includes a
    | _, _ => false
  | .jump b => b < d.blocks.length
  | .branch x y n =>
    d.locals[x]? == some .bool && y < d.blocks.length && n < d.blocks.length
  | .propagate x dest y n => match d.locals[x]? with
    | some (.result ok _) =>
      d.locals[dest]? == some ok && y < d.blocks.length && n < d.blocks.length
    | _ => false

-- Assumptions cannot write back loans. Only checked bodies may borrow them.
private def Ty.passable : Ty → Bool
  | .cursor | .cursorRef | .cell | .boolCell | .writeError | .array | .buffer | .allocator | .capture _ => false
  | .cause family => family.supportsCause && family.valid
  | .result t family => t.passable && family.valid
  | _ => true

private def validParams (params : List Ty) : Bool :=
  (params.takeWhile Ty.isCapture).all (fun t => t == .capture .usize || t == .capture .array) &&
    params.count .allocator ≤ 1 &&
    (params.dropWhile Ty.isCapture).all (fun t => t == .array || t.isCell || t == .allocator || t.passable)

def Program.wellFormed (p : Program) : Bool :=
  (p.bits == 32 || p.bits == 64) &&
    !p.root.params.any Ty.isCapture && p.root.params.count .array ≤ 1 &&
    (p.assumptions.all fun a => a.params.all Ty.passable && a.result.passable) &&
    (p.root :: p.helpers).all fun d =>
    validParams d.params && d.result.passable &&
    d.locals.take d.params.length == d.params.map Ty.localType && !d.blocks.isEmpty && d.blocks.all fun b =>
      b.exit.valid d && b.code.all (Instruction.valid p d)

structure Frame where
  function : Nat
  block : Nat
  offset : Nat
  slots : List (Option Value)
  deriving DecidableEq

def Frame.read (f : Frame) (i : Nat) : Option Value := f.slots[i]?.join

def Definition.start (d : Definition) (index : Nat) (args : List Value) : Frame :=
  ⟨index, 0, 0, args.map some ++ List.replicate (d.locals.length - args.length) none⟩

structure Site where
  caller : Nat
  block : Nat
  offset : Nat
  operation : List Nat
  handler : Nat
  deriving DecidableEq

inductive InputReply where
  | bytes (data : List Nat)
  | error (cause : ReadError)
  deriving DecidableEq

inductive WriteReply where
  | count (n : Nat)
  | error (cause : WriteError)
  deriving DecidableEq

inductive WriteWake where
  | ready | cancelled
  deriving DecidableEq

inductive HostReply where
  | read (reply : InputReply)
  | write (failure : Option WriteError)
  | writePrefix (reply : WriteReply)
  | wakeWrite (wake : WriteWake)
  | allocate (success : Bool)
  deriving DecidableEq

inductive Event where
  | input (limit : Nat) (reply : InputReply)
  | output (bytes : List Nat) (failure : Option WriteError)
  | writePrefix (bytes : List Nat) (reply : WriteReply)
  | parkWrite (bytes : List Nat)
  | wakeWrite (wake : WriteWake)
  | growth (capacity : Nat) (success : Bool) (released : Option Buffer)
  | cleanup (released : Option Buffer)
  | assumed (boundary : Boundary) (args : List Value) (answer : Value)
  | request (site : Site) (args : List Value)
  | reply (site : Site) (answer : Value)
  deriving DecidableEq

structure Continuation where
  frame : Frame
  dest : Nat
  site : Option Site
  deriving DecidableEq

structure Call where
  boundary : Boundary
  args : List Value
  answer : Value
  deriving DecidableEq

inductive Answer where
  | fixed (value : Value)
  | once (call : Call)
  | host (reply : HostReply)
  deriving DecidableEq

structure Machine where
  active : Frame
  callers : List Continuation
  answers : List Answer
  trace : List Event
  deriving DecidableEq

def Program.entry (p : Program) (args answers : List Value) : Option Machine := do
  guard (args.length == p.root.params.length && answers.length == p.assumptions.length)
  guard ((p.root.params.zip args).all fun (ty, v) => v.valid p.bits ty)
  guard ((p.assumptions.zip answers).all fun (a, v) => v.valid p.bits a.result)
  return ⟨p.root.start 0 args, [], answers.map Answer.fixed, []⟩

def Program.replayEntry (p : Program) (args : List Value) (calls : List Call) : Option Machine := do
  guard (args.length == p.root.params.length)
  guard ((p.root.params.zip args).all fun (ty, v) => v.valid p.bits ty)
  return ⟨p.root.start 0 args, [], calls.map Answer.once, []⟩

def Program.hostEntry (p : Program) (args : List Value) (replies : List HostReply) : Option Machine := do
  let m ← p.entry args []
  return {m with answers := replies.map Answer.host}

private def Machine.answer (m : Machine) (bits k : Nat) (a : Assumption)
    (args : List Value) : Option Value := do
  match m.answers with
  | .once c :: _ =>
    guard (c.boundary = a.boundary ∧ c.args = args)
    guard (c.answer.valid bits a.result)
    return c.answer
  | _ =>
    let .fixed v ← m.answers[k]? | none
    return v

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
  | .mul => if x * y < ty.limit bits then some (.scalar ty (x * y)) else none
  | .div => if y == 0 then none else some (.scalar ty (x / y))
  | .rem => if y == 0 then none else some (.scalar ty (x % y))
  | .wrappingAdd => some (.scalar ty ((x + y) % ty.limit bits))
  | .checkedAdd =>
    some (if x + y < ty.limit bits then .ok (.scalar ty (x + y)) else .error .overflow)

def byteAt? (xs : List Nat) (i : Nat) : Option Nat := xs[i]?

-- Mutable views retain the base slot and absolute endpoints, including
-- when the source of a new slice is itself a view.
private structure Region where
  owner : Nat
  first : Nat
  past : Nat
  deriving DecidableEq

private def Frame.region (f : Frame) (x : Nat) : Option Region := do
  match ← f.read x with
  | .bytes xs => return ⟨x, 0, xs.length⟩
  | .view owner a b => return ⟨owner, a, b⟩
  | _ => none

private def Frame.cellOwner (f : Frame) (x : Nat) : Nat :=
  match f.read x with
  | some (.cellRef owner) => owner
  | _ => x

private def Frame.value (f : Frame) (x : Nat) : Option Value := do
  match ← f.read x with
  | .cellRef owner => f.read owner
  | .view owner a b =>
    let .bytes xs ← f.read owner | none
    guard (a ≤ b && b ≤ xs.length)
    return .bytes ((xs.drop a).take (b - a))
  | v => return v

private def Region.disjoint (a b : Region) : Bool :=
  a.owner != b.owner || a.first == a.past || b.first == b.past ||
    a.past ≤ b.first || b.past ≤ a.first

private def evaluate (p : Program) (f : Frame) (ty : Ty) : Op → Option Value
  | .emptyBuffer => some (.buffer ⟨0, 0, []⟩)
  | .bufferView x => do
    let .buffer b ← f.read x | none
    return .bytes b.bytes
  | .constant n => some (.scalar ty n)
  | .signed n => some (.signed n)
  | .bytes xs => some (.bytes xs)
  | .fill b n => some (.bytes (List.replicate n b))
  | .copyArray x n => do
    let .bytes xs ← f.read x | none
    guard (xs.length == n)
    return .bytes xs
  | .slice x a b => do
    let .scalar .usize first ← f.read a | none
    let .scalar .usize past ← f.read b | none
    if ty == .array then
      let base ← f.region x
      guard (first ≤ past && base.first + past ≤ base.past)
      return .view base.owner (base.first + first) (base.first + past)
    let .bytes xs ← f.value x | none
    guard (first ≤ past && past ≤ xs.length)
    return .bytes ((xs.drop first).take (past - first))
  | .cursor x n => do
    let .bytes xs ← f.read x | none
    let .scalar .usize offset ← f.read n | none
    return .cursor xs offset
  | .cursorData x => do
    let .cursor xs _ ← f.value x | none
    return .bytes xs
  | .cursorOffset x => do
    let .cursor _ offset ← f.value x | none
    return .scalar .usize offset
  | .borrow x => return .cellRef x
  | .loadField x => do
    let .cell n ← f.value x | none
    return .scalar ty n
  | .wordPair a b => do
    let .wordPair name := ty | none
    let .scalar .usize first ← f.read a | none
    let .scalar .usize second ← f.read b | none
    return .wordPair name first second
  | .wordField x k => do
    let .wordPair _ a b ← f.read x | none
    return .scalar .usize (← [a, b][k]?)
  | .variantCtor index args => do
    match (← ty.variantFamily), (← args.mapM f.read) with
    | .numbered name variants payloadIndex, [] =>
      return .error (.numbered name variants payloadIndex index none)
    | .numbered name variants payloadIndex, [.scalar .usize n] =>
      return .error (.numbered name variants payloadIndex index (some n))
    | .located name variants problemName problems, [.scalar .usize offset, .scalar (.tag ..) problem] =>
      return .error (.located name variants problemName problems offset problem)
    | _, _ => none
  | .unwrapField x k => do
    match (← f.read x), k with
    | .error (.numbered _ _ _ _ (some n)), 0 => return .scalar .usize n
    | .error (.located _ _ _ _ offset _), 0 => return .scalar .usize offset
    | .error (.located _ _ name problems _ problem), 1 => return .scalar (.tag name problems) problem
    | _, _ => none
  | .someByte x => do
    let .scalar .u8 n ← f.read x | none
    return .optionalByte (some n)
  | .noByte => return .optionalByte none
  | .someBytes x => do
    let .bytes xs ← f.read x | none
    return .optionalBytes (some xs)
  | .noBytes => return .optionalBytes none
  | .isSome x => do
    match ← f.read x with
    | .optionalByte b => return boolean b.isSome
    | .optionalBytes xs => return boolean xs.isSome
    | _ => none
  | .copy x | .take x => f.read x
  | .copyResult x => do
    let v ← f.read x
    guard (v.valid p.bits ty)
    return v
  | .neg x => do
    let .scalar .bool n ← f.read x | none
    return boolean (n == 0)
  | .len x => do
    match ← f.value x with
    | .bytes xs => return .scalar .usize xs.length
    | .arguments xs => return .scalar .usize xs.length
    | _ => none
  | .index x k => do
    let .scalar .usize i ← f.read k | none
    match ← f.value x with
    | .bytes xs => return .scalar .u8 (← byteAt? xs i)
    | .arguments xs => return .bytes (← xs[i]?)
    | _ => none
  | .getByte x k => do
    let .bytes xs ← f.value x | none
    let .scalar .usize i ← f.read k | none
    return match byteAt? xs i with
      | some b => .ok (.scalar .u8 b)
      | none => .error .bounds
  | .binary op a b => do
    let .scalar t x ← f.read a | none
    let .scalar _ y ← f.read b | none
    op.eval p.bits t x y
  | .ok x => return .ok (← f.read x)
  | .isCase x test => do
    match (← f.read x), test with
    | .ok _, .ok | .error _, .error => return boolean true
    | .ok (.scalar .bool n), .boolean b => return boolean ((n == 1) == b)
    | .error .bounds, .bounds => return boolean true
    | .error (.read e), .read cause => return boolean (decide (e = cause))
    | .error (.write e), .write cause => return boolean (decide (e = cause))
    | .error (.numbered _ _ _ i _), .variant index => return boolean (i == index)
    | .error (.located ..), .variant index => return boolean (index == 0)
    | .ok _, _ | .error _, _ => return boolean false
    | _, _ => none
  | .payload x => do
    match ← f.read x with
    | .ok v => return v
    | .optionalByte (some n) => return .scalar .u8 n
    | .optionalBytes (some xs) => return .bytes xs
    | _ => none
  | .error e => some (.error e)
  | .writeCause x => do
    let .error (.write cause) ← f.read x | none
    return .error (.write cause)
  | .uncertain n e => do
    let .scalar .usize confirmed ← f.read n | none
    let .error (.write cause) ← f.read e | none
    return .error (.uncertain confirmed cause)
  | .writeZero n => do
    let .scalar .usize confirmed ← f.read n | none
    return .error (.writeZero confirmed)
  | .stdin .. | .stdout .. | .writePrefix .. | .writeWhenReady .. | .free .. | .clear .. | .grow ..
  | .call .. | .setOffset .. | .storeField .. | .storeByte .. => none  -- These also update the frame in advance.

inductive State where
  | running (machine : Machine)
  | returned (v : Value) (trace : List Event)
  | stuck (trace : List Event)
  deriving DecidableEq

private def Frame.store (f : Frame) (dest : Nat) (v : Value) : Frame :=
  { f with slots := f.slots.set dest (some v) }

-- Only apply can extend the history. An instruction emits at most one event.
inductive Transition where
  | resume (active : Frame) (callers : List Continuation) (event : Option Event := none)
  | finish (value : Value)

private def consume : List Answer → Event → List Answer
  | .once _ :: rest, .assumed .. => rest
  | .host _ :: rest, .input .. | .host _ :: rest, .output ..
  | .host _ :: rest, .parkWrite .. | .host _ :: rest, .wakeWrite ..
  | .host _ :: rest, .writePrefix .. | .host _ :: rest, .growth .. => rest
  | answers, _ => answers

def Transition.apply (answers : List Answer) (trace : List Event) : Transition → State
  | .resume f k none => .running ⟨f, k, answers, trace⟩
  | .resume f k (some e) => .running ⟨f, k, consume answers e, trace ++ [e]⟩
  | .finish v => .returned v trace

def leave (stack : List Continuation) (v : Value) : Transition :=
  match stack with
  | [] => .finish v
  | c :: rest => .resume (c.frame.store c.dest v) rest (c.site.map fun site => .reply site v)

private def suspend (next : Frame) (params : List Ty) (args : List Nat) : Option Frame := do
  if !params.any Ty.loan then return next
  let mut saved := next
  let mut taken : List Region := []
  for ⟨ty, _, slot⟩ in loans params args do
    if ty == .capture .usize || ty.isCell then
      let slot := saved.cellOwner slot
      guard (saved.read slot).isSome
      saved := {saved with slots := saved.slots.set slot none}
      continue
    let region ← next.region slot
    guard (taken.all (region.disjoint ·))
    taken := region :: taken
    if region.owner == slot then
      saved := {saved with slots := saved.slots.set slot none}
  return saved

def restoreRange (parent bytes : List Nat) (a b : Nat) :=
  parent.take a ++ bytes ++ parent.drop b

-- Re-read the parent's current bytes for each writeback. An earlier
-- parameter may already have restored a neighbouring range.
private def Frame.restore (f : Frame) (slot : Nat) (bytes : List Nat) : Option Frame := do
  match f.read slot with
  | none => return f.store slot (.bytes bytes)
  | some (.view owner a b) =>
    guard (a + bytes.length == b)
    if a == b then return f
    let .bytes parent ← f.read owner | none
    guard (b ≤ parent.length)
    return f.store owner (.bytes (restoreRange parent bytes a b))
  | _ => none

def readReplyFits (bytes : List Nat) : Value → Bool
  | .ok (.scalar .usize n) => n ≤ bytes.length
  | .error (.read _) => true
  | _ => false

-- The saved offset is immediately after the call. Recover the exact
-- parameter mapping from that instruction on every return path.
private def returning (p : Program) (m : Machine) (d : Definition) (v : Value) :
    Option Transition := do
  match m.answers with
  | .once _ :: _ | .host _ :: _ => guard (!m.callers.isEmpty)
  | _ => pure ()
  let writeReply := d.result == .result .usize .write && (m.callers.head?.bind Continuation.site).isSome
  if !d.params.any Ty.loan && !writeReply then return leave m.callers v
  if m.callers.isEmpty && m.active.function == 0 then return .finish v
  let c :: rest := m.callers | none
  let parent ← p.lookup c.frame.function
  let block ← parent.blocks[c.frame.block]?
  let call ← block.code[c.frame.offset - 1]?
  let .call target args := call.op | none
  let child ← match target with
    | .body i | .handler _ i _ => some i
    | .assumed _ => none
  guard (child == m.active.function)
  if let .handler _ _ .writeCount := target then
    let .bytes xs ← c.frame.read (← args.getLast?) | none
    match v with
    | .ok (.scalar .usize n) => guard (n ≤ xs.length)
    | .error (.write _) => pure ()
    | _ => none
  let mut frame := c.frame
  for ⟨ty, param, slot⟩ in loans d.params args do
    let value ← m.active.read param
    if ty == .capture .usize || ty.isCell then
      frame := frame.store (frame.cellOwner slot) value
      continue
    let .bytes xs := value | none
    if let .handler _ _ .readCount := target then
      if ty == .array then guard (readReplyFits xs v)
    frame ← frame.restore slot xs
  return leave ({c with frame} :: rest) v

private def growBuffer (bits : Nat) (m : Machine) (next : Frame) (dest x y a : Nat) :
    Option Transition := do
  let .allocator ← next.read a | none
  let .buffer b ← next.read x | none
  let .bytes xs ← next.read y | none
  let required := b.bytes.length + xs.length
  let failed := next.store dest (.error .memory)
  if required ≥ 2^bits then return .resume failed m.callers
  let appended := fun block : Buffer =>
    (next.store x (.buffer {block with bytes := b.bytes ++ xs})).store dest (.ok (.scalar .unit 0))
  if required ≤ b.capacity then return .resume (appended b) m.callers
  let .host (.allocate success) :: _ := m.answers | none
  let capacity := max required (min (2^bits - 1) (2 * b.capacity))
  if !success then return .resume failed m.callers (some (.growth capacity false none))
  let request := 1 + m.trace.countP (fun e => match e with | .growth .. => true | _ => false)
  return .resume (appended ⟨request, capacity, []⟩) m.callers (some (.growth capacity true b.live))

private def writeBytes (m : Machine) (next : Frame) (dest x : Nat) (wait : Bool) :
    Option Transition := do
  let f := m.active
  let .bytes xs ← f.read x | none
  if let some .waitingWrite := f.read dest then
    let .host (.wakeWrite wake) :: _ := m.answers | none
    let out := match wake with
      | .ready => {f with slots := f.slots.set dest none}
      | .cancelled => next.store dest (.error (.write .Cancelled))
    return .resume out m.callers (some (.wakeWrite wake))
  let .host (.writePrefix reply) :: _ := m.answers | none
  if wait && reply == .error .WouldBlock then
    return .resume (f.store dest .waitingWrite) m.callers (some (.parkWrite xs))
  let result : Value := match reply with
    | .count n => if n ≤ xs.length then .ok (.scalar .usize n) else .error (.write .BindingError)
    | .error e => .error (.write e)
  return .resume (next.store dest result) m.callers (some (.writePrefix xs reply))

private def advance (p : Program) (m : Machine) : Option Transition := do
  let f := m.active
  let d ← p.lookup f.function
  let block ← d.blocks[f.block]?
  if let some i := block.code[f.offset]? then
    let next := {f with offset := f.offset + 1}
    if let .grow x y a := i.op then return ← growBuffer p.bits m next i.dest x y a
    if let .clear x := i.op then
      let .buffer b ← f.read x | none
      let updated := next.store x (.buffer {b with bytes := []})
      return .resume (updated.store i.dest (.scalar .unit 0)) m.callers
    if let .free x a := i.op then
      let .allocator ← f.read a | none
      let .buffer b ← f.read x | none
      let out := {next with slots := f.slots.set x none}
      return .resume (out.store i.dest (.scalar .unit 0)) m.callers (some (.cleanup b.live))
    if let .stdin x := i.op then
      let region ← f.region x
      let .bytes xs ← f.read region.owner | none
      let .host (.read reply) :: _ := m.answers | none
      let limit := region.past - region.first
      let event := some (Event.input limit reply)
      match reply with
      | .error e => return .resume (next.store i.dest (.error (.read e))) m.callers event
      | .bytes data =>
        guard (data.length ≤ limit && data.all (· < 256))
        let bytes := restoreRange xs data region.first (region.first + data.length)
        let updated := next.store region.owner (.bytes bytes)
        return .resume (updated.store i.dest (.ok (.scalar .usize data.length))) m.callers event
    if let .writePrefix x := i.op then
      return ← writeBytes m next i.dest x false
    if let .writeWhenReady x := i.op then
      return ← writeBytes m next i.dest x true
    if let .stdout x := i.op then
      let .bytes xs ← f.read x | none
      let .host (.write failure) :: _ := m.answers | none
      let result : Value := match failure with
        | none => .ok (.scalar .unit 0)
        | some e => .error (.write e)
      return .resume (next.store i.dest result) m.callers (some (.output xs failure))
    if let .setOffset x v := i.op then
      let .cursor xs _ ← f.value x | none
      let .scalar .usize n ← f.read v | none
      let updated := next.store (f.cellOwner x) (.cursor xs n)
      return .resume (updated.store i.dest (.scalar .unit 0)) m.callers
    if let .storeField x v := i.op then
      let .cell _ ← f.value x | none
      let .scalar _ n ← f.read v | none
      let updated := next.store (f.cellOwner x) (.cell n)
      return .resume (updated.store i.dest (.scalar .unit 0)) m.callers
    if let .storeByte x k b := i.op then
      let region ← f.region x
      let .bytes xs ← f.read region.owner | none
      let .scalar .usize index ← f.read k | none
      let .scalar .u8 byte ← f.read b | none
      guard (region.first + index < region.past && region.past ≤ xs.length)
      let updated := next.store region.owner (.bytes (xs.set (region.first + index) byte))
      return .resume (updated.store i.dest (.scalar .unit 0)) m.callers
    if let .call target operands := i.op then
      let args ← operands.mapM f.value
      match target with
      | .assumed k =>
        let a ← p.assumptions[k]?
        let v ← m.answer p.bits k a args
        return .resume (next.store i.dest v) m.callers (some (.assumed a.boundary args v))
      | .body k | .handler _ k _ =>
        let child ← p.lookup k
        let site : Option Site := match target with
          | .handler name _ _ => some ⟨f.function, f.block, f.offset, name, k⟩
          | _ => none
        let saved ← suspend next child.params operands
        return .resume (child.start k args) (⟨saved, i.dest, site⟩ :: m.callers)
          (site.map fun s => .request s (args.drop (child.params.takeWhile Ty.isCapture).length))
    let value ← evaluate p f (← d.locals[i.dest]?) i.op
    let out := match i.op with
      | .take x => {next with slots := f.slots.set x none}
      | _ => next
    return .resume (out.store i.dest value) m.callers
  guard (f.offset == block.code.length)
  let jump := fun b => {f with block := b, offset := 0}
  match block.exit with
  | .ret x => returning p m d (← f.read x)
  | .retUnit => returning p m d (.scalar .unit 0)
  | .retError x =>
    let .error e ← f.read x | none
    returning p m d (.error e)
  | .jump b => return .resume (jump b) m.callers
  | .branch test yes no =>
    let .scalar .bool n ← f.read test | none
    return .resume (jump (if n == 1 then yes else no)) m.callers
  | .propagate src dest success failure =>
    match ← f.read src with
    | .ok v => return .resume ((jump success).store dest v) m.callers
    | .error _ => return .resume (jump failure) m.callers
    | _ => none

def step (p : Program) (m : Machine) : State :=
  match advance p m with
  | some t => t.apply m.answers m.trace
  | none => .stuck m.trace

def State.history : State → List Event
  | .running m => m.trace
  | .returned _ trace | .stuck trace => trace

theorem step_history (p : Program) (m : Machine) :
    (step p m).history = m.trace ∨ ∃ e, (step p m).history = m.trace ++ [e] := by
  unfold step
  cases advance p m with
  | none => exact .inl rfl
  | some t =>
    cases t with
    | finish => exact .inl rfl
    | resume _ _ event =>
      cases event with
      | none => exact .inl rfl
      | some e => exact .inr ⟨e, rfl⟩

inductive Steps (p : Program) : State → State → Prop where
  | refl (s) : Steps p s s
  | next (m s) : Steps p (step p m) s → Steps p (.running m) s

def Diverges (p : Program) (start : Machine) : Prop :=
  ∃ path : Nat → Machine, path 0 = start ∧ ∀ n, step p (path n) = .running (path (n+1))

-- A running state at the fuel limit records where exploration stopped.
def explore (p : Program) : Nat → State → State
  | n+1, .running m => explore p n (step p m)
  | _, s => s

theorem explore_steps (p : Program) (fuel : Nat) (s : State) :
    Steps p s (explore p fuel s) := by
  induction fuel generalizing s with
  | zero => exact .refl _
  | succ n ih =>
    cases s with
    | running m => exact .next m _ (ih _)
    | returned _ | stuck _ => exact .refl _

def Program.run (p : Program) (fuel : Nat) (args : List Value)
    (answers : List Value := []) : Option State := do
  guard p.wellFormed
  return explore p fuel (.running (← p.entry args answers))

def Program.replay (p : Program) (fuel : Nat) (args : List Value) (calls : List Call) :
    Option State := do
  guard p.wellFormed
  return explore p fuel (.running (← p.replayEntry args calls))

variable {p : Program} {s t u : State}

theorem Steps.trans (a : Steps p s t) (b : Steps p t u) : Steps p s u := by
  induction a with
  | refl => exact b
  | next m _ _ ih => exact .next m _ (ih b)

theorem Steps.of_explore {n : Nat} (h : explore p n s = t) : Steps p s t :=
  h ▸ explore_steps p n s

theorem Steps.finite (h : Steps p s t) : ∃ n, explore p n s = t := by
  induction h with
  | refl => exact ⟨0, rfl⟩
  | next _ _ _ ih =>
    obtain ⟨n, e⟩ := ih
    exact ⟨n + 1, e⟩

theorem Steps.remaining {v trace} (h : Steps p s (.returned v trace)) (prefixRun : Steps p s u) :
    Steps p u (.returned v trace) := by
  induction prefixRun with
  | refl => exact h
  | next _ _ _ ih =>
    cases h with
    | next _ _ rest => exact ih rest

theorem Steps.noDivergence {m v trace} (h : Steps p (.running m) (.returned v trace)) :
    ¬ Diverges p m := by
  obtain ⟨n, finish⟩ := h.finite
  rintro ⟨path, rfl, next⟩
  suffices ∀ i, explore p n (.running (path i)) ≠ .returned v trace from this 0 finish
  clear finish h
  induction n with
  | zero => intro i; simp [explore]
  | succ n ih =>
    intro i
    rw [explore, next]
    exact ih _

theorem explore.stable {v trace n} (h : explore p n s = .returned v trace)
    (fuel : Nat) (enough : n ≤ fuel) : explore p fuel s = .returned v trace := by
  induction n generalizing s fuel with
  | zero =>
    change s = _ at h
    subst s
    cases fuel <;> rfl
  | succ n ih =>
    cases fuel with
    | zero => omega
    | succ fuel =>
      cases s with
      | running m => exact ih h fuel (by omega)
      | returned _ _ | stuck _ => exact h

end Alunan.V3
