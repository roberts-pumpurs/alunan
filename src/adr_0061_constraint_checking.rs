//! Each block is a relation over its incoming locals. A rule for each edge
//! carries their new values to the successor, including loop back edges.
use crate::{
    arithmetic::requirement,
    data::*,
    diagnostic::{Error, Result},
};
use la_arena::ArenaMap;
use std::time::Instant;
use z3::{
    Fixedpoint, FuncDecl, Params, SatResult, Sort,
    ast::{Ast, Bool, Int, forall_const},
};

// A record holds a snapshot of each value or view length. Keep them
// separate so a guard on one field cannot prove a fact about another.
#[derive(Clone, Default)]
struct State {
    locals: ArenaMap<LocalId, Int>,
    fields: ArenaMap<LocalId, Vec<Int>>,
    // On a validation failure the offset is inside the original input.
    // A negative length means the validation site is unknown.
    utf8_lengths: ArenaMap<LocalId, Int>,
}

impl std::ops::Index<LocalId> for State {
    type Output = Int;
    fn index(&self, id: LocalId) -> &Int {
        &self.locals[id]
    }
}

impl State {
    fn initial(body: &Body) -> Self {
        let mut state = Self::default();
        let track_offsets = body
            .blocks
            .values()
            .flat_map(|b| &b.instructions)
            .any(|i| matches!(i.op, Op::Utf8Offset(_)));
        for (id, local) in body.locals.iter() {
            state.locals.insert(id, Int::fresh_const("local"));
            if track_offsets
                && matches!(local.0,
                Ty::Result(_, errors) | Ty::Error(errors) | Ty::BorrowedError(errors)
                if errors.contains(Errors::UTF8))
            {
                state
                    .utf8_lengths
                    .insert(id, Int::fresh_const("utf8_length"));
            }
            if let Some(record) = local.0.record() {
                state.fields.insert(
                    id,
                    (0..record.width)
                        .map(|_| Int::fresh_const("field"))
                        .collect(),
                );
            }
        }
        state
    }

    fn values(&self) -> impl Iterator<Item = &Int> {
        self.locals
            .values()
            .chain(self.fields.values().flatten())
            .chain(self.utf8_lengths.values())
    }

    fn assign(&mut self, body: &Body, inst: &Instruction, result: Int, vars: &mut Vec<Int>) {
        if self.utf8_lengths.get(inst.dest).is_some() {
            let length = match inst.op {
                Op::Utf8(bytes) => Some(&self[bytes]),
                Op::Copy(src) | Op::Take(src) => self.utf8_lengths.get(src),
                _ => None,
            };
            self.utf8_lengths.insert(
                inst.dest,
                length.cloned().unwrap_or_else(|| Int::from_i64(-1)),
            );
        }
        // A store preserves the initialized length. Growth, a mutable call
        // or a handler capture can change it without defining a new owner.
        let mut forget_length = |id: LocalId| {
            if let Some(owner) = body.sequence_owner(id) {
                let length = Int::fresh_const("sequence_length");
                vars.push(length.clone());
                self.locals.insert(owner, length);
            }
        };
        match inst.op {
            Op::Append { buffer, .. } => forget_length(buffer.local),
            Op::CheckLive(id) => forget_length(id),
            Op::Call(_, ref args, _) => args.iter().copied().for_each(forget_length),
            Op::StoreRef(reference, rhs) => {
                self.locals.insert(reference, self[rhs].clone());
            }
            Op::StoreField(src, i, rhs) => self.fields[src][i] = self[rhs].clone(),
            Op::ForgetField(src, i) => {
                let field = Int::fresh_const("changed_field");
                vars.push(field.clone());
                self.fields[src][i] = field;
            }
            _ => {}
        }
        if let Some(fields) = self.fields.get(inst.dest) {
            let next = match &inst.op {
                Op::LendFields(src, indices) => indices
                    .iter()
                    .map(|&i| self.fields[*src][i].clone())
                    .collect(),
                Op::Record(ids) => ids.iter().map(|&id| self[id].clone()).collect(),
                Op::Copy(src) | Op::Take(src) => self.fields[*src].clone(),
                // A new call on a loop iteration can return different fields.
                _ => fields
                    .iter()
                    .map(|_| {
                        let field = Int::fresh_const("field");
                        vars.push(field.clone());
                        field
                    })
                    .collect(),
            };
            self.fields.insert(inst.dest, next);
        }
        self.locals.insert(inst.dest, result);
    }
}

// Retain the last inputs and answer at each call site of a helper used
// in a bound. These are solver variables only. On a loop back edge the
// stored inputs still describe the earlier call, even if a local changed.
fn numeric_call(op: &Op) -> Option<(usize, &[LocalId])> {
    match op {
        Op::BoundCall(f, args, _) => Some((*f, args)),
        Op::Call(Target::Function(call), args, _) => Some((call.function, args)),
        _ => None,
    }
}

#[derive(Default)]
struct Observations {
    sites: std::collections::BTreeMap<usize, Vec<(LocalId, usize)>>,
    width: usize,
}

impl Observations {
    fn new(body: &Body) -> Self {
        let mut history = Self::default();
        let instructions = || body.blocks.values().flat_map(|b| &b.instructions);
        for inst in instructions() {
            if let Op::BoundCall(f, _, _) = inst.op {
                history.sites.entry(f).or_default();
            }
        }
        if !history.sites.is_empty() {
            for inst in instructions() {
                if let Some((f, args)) = numeric_call(&inst.op)
                    && let Some(sites) = history.sites.get_mut(&f)
                {
                    sites.push((inst.dest, history.width));
                    history.width += args.len() + 1;
                }
            }
        }
        history
    }

    fn observe(
        &self,
        inst: &Instruction,
        result: &Int,
        state: &State,
        history: &mut [Int],
        path: &mut Bool,
    ) {
        let Some((f, args)) = numeric_call(&inst.op) else {
            return;
        };
        let Some(sites) = self.sites.get(&f) else {
            return;
        };
        for &(_, start) in sites {
            let previous = &history[start];
            let mut same = vec![previous.ge(0)];
            for (i, &id) in args.iter().enumerate() {
                same.push(history[start + 1 + i].eq(&state[id]));
            }
            *path = Bool::and(&[&*path, &Bool::and(&same).implies(result.eq(previous))]);
        }
        let &(_, start) = sites.iter().find(|(id, _)| *id == inst.dest).unwrap();
        history[start] = result.clone();
        for (i, &id) in args.iter().enumerate() {
            history[start + 1 + i] = state[id].clone();
        }
    }
}

fn at(block: &FuncDecl, values: &State, history: &[Int], max: &Int) -> Bool {
    let mut args: Vec<&dyn Ast> = values.values().map(|x| x as &dyn Ast).collect();
    args.extend(history.iter().map(|x| x as &dyn Ast));
    args.push(max);
    block.apply(&args).as_bool().unwrap()
}

fn rule(fp: &Fixedpoint, vars: &[Int], premise: &Bool, conclusion: &Bool) {
    let bounds: Vec<&dyn Ast> = vars.iter().map(|x| x as &dyn Ast).collect();
    fp.add_rule(
        &forall_const(&bounds, &[], &premise.implies(conclusion)),
        None,
    );
}

fn fits(n: &Int, max: &Int) -> Bool {
    Bool::and(&[n.ge(0), n.le(max)])
}

fn flag(b: Bool) -> Int {
    b.ite(&Int::from_i64(1), &Int::from_i64(0))
}

pub fn satisfies(
    value: &Int,
    bound: &crate::adr_0042_reusable_indices::Conditions<LocalId>,
    mut term: impl FnMut(LocalId) -> Int,
) -> Bool {
    use crate::adr_0042_reusable_indices::Limit;
    let clauses = bound
        .clauses
        .iter()
        .map(|clause| {
            let terms = clause
                .iter()
                .map(|(op, limit)| {
                    let n = match limit {
                        Limit::Call(..) => unreachable!("lowered before proof"),
                        Limit::Slot(id) => term(*id),
                        Limit::Literal(n) => Int::from_u64(*n as u64),
                    };
                    match op {
                        Binary::Eq => value.eq(&n),
                        Binary::Ne => value.ne(&n),
                        Binary::Lt => value.lt(&n),
                        Binary::Le => value.le(&n),
                        Binary::Gt => value.gt(&n),
                        Binary::Ge => value.ge(&n),
                        Binary::Add | Binary::Sub | Binary::Mul | Binary::Div | Binary::Rem => {
                            unreachable!()
                        }
                    }
                })
                .collect::<Vec<_>>();
            Bool::or(&terms)
        })
        .collect::<Vec<_>>();
    Bool::and(&clauses)
}

fn value(body: &Body, inst: &Instruction, state: &State, vars: &mut Vec<Int>, max: &Int) -> Int {
    match &inst.op {
        Op::Array(crate::moves::ArrayInit::Copy(src), _) => state[*src].clone(),
        Op::Array(crate::moves::ArrayInit::Fill(_), _) => state[inst.dest].clone(),
        Op::Slice(_, start, end) => &state[*end] - &state[*start],
        Op::BufferView(id) if let Some(owner) = body.sequence_owner(*id) => state[owner].clone(),
        // A field can grow or clear before the record is split.
        Op::Field(src, index) | Op::FieldAddress(src, index)
            if body.sequence_owner(inst.dest).is_none() =>
        {
            state.fields[*src][*index].clone()
        }
        Op::Record(_)
        | Op::LendFields(..)
        | Op::Pair(_)
        | Op::Abort
        | Op::CheckEscape(..)
        | Op::CheckCallbackExit(_)
        | Op::ReserveRelease(_)
        | Op::FixedArena(_)
        | Op::OpenArena(_)
        | Op::EndGrant(_)
        | Op::EndAllocator(_)
        | Op::Reset(_)
        | Op::CheckLive(_)
        | Op::EmptyBuffer
        | Op::Free { .. }
        | Op::Clear(_)
        | Op::Swap(_)
        | Op::Append { .. }
        | Op::ByteRef(..)
        | Op::StoreField(..)
        | Op::BorrowPlace(_)
        | Op::ForgetField(..)
        | Op::StoreRef(..)
        | Op::Store(..)
        | Op::CheckPredicate(..)
        | Op::CheckDecrease(_)
        | Op::CheckProgress(_)
        | Op::AssumeLimit(..)
        | Op::CheckLimit(..)
        | Op::CheckRead(..) => Int::from_i64(0),
        Op::SliceLiteral(parts) => Int::from_u64(parts.len() as u64),
        Op::Bytes(bytes) => Int::from_u64(bytes.len() as u64),
        Op::BoundCall(_, _, Some(n)) | Op::BoundLiteral(n) | Op::Constant(n) => {
            Int::from_u64(*n as u64)
        }
        // The enum uses the error representation, but the outer Result succeeded.
        Op::Ok(x) if matches!(body.locals[*x].0, Ty::Error(_)) => Int::from_i64(0),
        Op::Convert(Conversion::WidenU32 | Conversion::WidenU64 | Conversion::WidenUsize, x)
        | Op::Convert(Conversion::ToInt, x)
        | Op::SnapshotLimit(x)
        | Op::MoveBuffer(x)
        | Op::Take(x)
        | Op::SetInfoExit(x, _)
        | Op::Inject(x, _)
        | Op::WrapError(x, _)
        | Op::ReadSuccess(x)
        | Op::Payload(x)
        | Op::Copy(x)
        | Op::Len(x)
        | Op::Ok(x) => state[*x].clone(),
        // Preserve the mathematical sum through moves. Only a successful
        // payload extraction establishes that the sum fits the target.
        Op::CheckedAdd(a, b) => &state[*a] + &state[*b],
        Op::WrappingAdd(a, b) => {
            let sum = &state[*a] + &state[*b];
            sum.le(max).ite(&sum, &(&sum - max - 1))
        }
        Op::Not(x) => flag(state[*x].eq(0)),
        Op::Binary(op, a, b) => {
            let (x, y) = (&state[*a], &state[*b]);
            // Keep the full bit pattern in storage. In particular -1i64
            // must remain distinct from the solver's failed Result.
            let ordered;
            let (x, y) = if let Some(bit) = body.locals[*a].0.sign_bit() {
                let sign = Int::from_u64(bit as u64);
                let signed = |n: &Int| n.ge(&sign).ite(&(n - &sign), &(n + &sign));
                ordered = (signed(x), signed(y));
                (&ordered.0, &ordered.1)
            } else {
                (x, y)
            };
            match op {
                Binary::Add => x + y,
                Binary::Sub => x - y,
                Binary::Mul => x * y,
                // Variable division is nonlinear. Keep its range below and
                // use exact integer arithmetic for positive literal divisors.
                Binary::Div if y.as_u64().is_some_and(|n| n > 0) => x.div(y),
                Binary::Rem if y.as_u64().is_some_and(|n| n > 0) => x.modulo(y),
                Binary::Div | Binary::Rem => {
                    let result = Int::fresh_const("division");
                    vars.push(result.clone());
                    result
                }
                Binary::Lt => flag(x.lt(y)),
                Binary::Le => flag(x.le(y)),
                Binary::Gt => flag(x.gt(y)),
                Binary::Ge => flag(x.ge(y)),
                Binary::Eq => flag(x.eq(y)),
                Binary::Ne => flag(x.ne(y)),
            }
        }
        // Independent unknowns overapproximate bytes and call results.
        Op::NoView if body.locals[inst.dest].0 == Ty::Optional(OptionItem::U8) => {
            Int::from_u64(OptionItem::NO_BYTE as u64)
        }
        Op::NoView
        | Op::EnumError(..)
        | Op::ScalarError(..)
        | Op::PairError(..)
        | Op::Recovery(_) => Int::from_i64(-1),
        // Floating-point comparisons cannot supply integer order facts.
        Op::Bits(..)
        | Op::Convert(Conversion::LowByte, _)
        | Op::FloatBinary(..)
        | Op::UnwrapError(..)
        | Op::Concat(..)
        | Op::IsSome(_)
        | Op::MatchesPath(..)
        | Op::SliceText(..)
        | Op::FindText(..)
        | Op::Utf8(_)
        | Op::Part(..)
        | Op::BoundLength
        | Op::IsMember(..)
        | Op::IsInfoExit(..)
        | Op::IsCase(..)
        | Op::Rust(..)
        | Op::Utf8Offset(_)
        | Op::Utf8Incomplete(_)
        | Op::PanicCode(_)
        | Op::Field(..)
        | Op::FieldAddress(..)
        | Op::FieldView(..)
        | Op::BufferView(_)
        | Op::GetByte(..)
        | Op::Index(..)
        | Op::LoadRef(_)
        | Op::BoundCall(..)
        | Op::Call(..)
        | Op::Comptime(..)
        | Op::Failure(_)
        | Op::Read(_)
        | Op::FileRead(..)
        | Op::FileAppendSome(..)
        | Op::ForgetCounter
        | Op::OpenFile { .. }
        | Op::LendFile(_)
        | Op::CloseFile(..)
        | Op::FileAppend(..)
        | Op::SyncFile(..)
        | Op::Write(_, _) => {
            let var = Int::fresh_const("unknown");
            vars.push(var.clone());
            var
        }
    }
}

pub const BUDGET: u32 = 16_000_000;

// Z3 omits zero counters. The count belongs to the context, not the query.
pub fn work(stats: z3::Statistics) -> u32 {
    match stats.value("rlimit count") {
        Some(z3::StatisticsValue::UInt(count)) => count,
        None => 0,
        _ => unreachable!("expected an integer Z3 resource counter"),
    }
}

pub fn check(
    body: &Body,
    declaration: &Span,
    trace: Option<&str>,
    cache: Option<&crate::adr_0038_cache_lifetime::Cache>,
    remaining: u32,
    cursors: &[crate::termination::CursorLoop],
) -> Result<Vec<(usize, Span)>> {
    // Arithmetic cache entries omit event-loop exits and the cursor
    // fields that each caller preserves on its back edge.
    let check_exit =
        !cursors.is_empty() || body.event_loops.values().any(|event| event.owner.is_some());
    if !check_exit
        && !body.blocks.values().any(|b| {
            b.instructions
                .iter()
                .any(|i| requirement(body, i).is_some())
        })
    {
        return Ok(Vec::new());
    }
    // A tail call ends its block. Always read targets and sites from
    // this revision, even when reusing every local arithmetic proof.
    let tails: Vec<_> = body
        .blocks
        .values()
        .filter_map(|block| {
            let inst = block.instructions.last()?;
            match inst.op {
                Op::Call(Target::Tail(next), ..) => Some((next, inst.site)),
                _ => None,
            }
        })
        .collect();
    let proof = cache
        .filter(|_| !check_exit)
        .map(|c| c.arithmetic(body, BUDGET));
    let forwarding = if let Some(flags) = proof.as_ref().and_then(|p| p.transfers(tails.len())) {
        if let Some(name) = trace {
            eprintln!("reuse arithmetic({name}) graph and proof settings unchanged");
        }
        flags
    } else {
        if let Some(name) = trace {
            eprintln!("rerun arithmetic({name}) no matching proof");
        }
        // Keep the solver's choice of loop invariants independent of which
        // earlier proofs happened to miss the cache.
        let flags = z3::with_z3_config(&z3::Config::new(), || {
            check_with_budget(body, declaration, trace, remaining, cursors)
        })?;
        assert_eq!(flags.len(), tails.len());
        if let Some(proof) = proof
            && let Err(error) = proof.publish_transfers(&flags)
            && let Some(name) = trace
        {
            eprintln!("could not save arithmetic({name}): {error}");
        }
        flags
    };
    Ok(tails
        .into_iter()
        .zip(forwarding)
        .filter(|(_, equal)| *equal)
        .map(|((next, site), _)| (next, body.sites[site].clone()))
        .collect())
}

fn decreases(state: &State, pairs: impl DoubleEndedIterator<Item = (LocalId, LocalId)>) -> Bool {
    pairs
        .rev()
        .fold(Bool::from_bool(false), |rest, (old, new)| {
            let equal = state[new].eq(&state[old]);
            Bool::or(&[state[new].lt(&state[old]), Bool::and(&[equal, rest])])
        })
}

// A nonempty sequence of back edges returning to the same counters
// is necessary for an infinite run over finite unsigned values. Joining
// steps only by those counters can introduce extra paths, so a possible
// repetition means the proof failed, not that the program loops forever.
fn repeated_counters(
    fp: &Fixedpoint,
    index: usize,
    vars: &[Int],
    step: &Bool,
    state: &State,
    counters: &[LoopCounter],
) -> Bool {
    let int = Sort::int();
    let steps = FuncDecl::new(
        format!("steps{index}"),
        &vec![&int; counters.len() * 2],
        &Sort::bool(),
    );
    fp.register_relation(&steps);
    let reaches = |start: &[Int], end: &[Int]| {
        let args: Vec<&dyn Ast> = start.iter().chain(end).map(|v| v as &dyn Ast).collect();
        steps.apply(&args).as_bool().unwrap()
    };
    let (before, after): (Vec<_>, Vec<_>) = counters
        .iter()
        .map(|c| (state[c.before].clone(), state[c.after].clone()))
        .unzip();
    rule(fp, vars, step, &reaches(&before, &after));

    let initial: Vec<_> = counters
        .iter()
        .map(|_| Int::fresh_const("initial"))
        .collect();
    let mut bound = vars.to_vec();
    bound.extend_from_slice(&initial);
    rule(
        fp,
        &bound,
        &Bool::and(&[step, &reaches(&initial, &before)]),
        &reaches(&initial, &after),
    );

    let goal = Bool::fresh_const("repeats");
    fp.register_relation(&goal.decl());
    rule(fp, &initial, &reaches(&initial, &initial), &goal);
    goal
}

enum Alternative {
    Repetition(Bool),
    NonIncreasing(usize, Bool),
}

struct Obligation<'a> {
    violation: Bool,
    target: Bool,
    span: Span,
    message: &'static str,
    read_contract: bool,
    limit: Option<&'a crate::aliases::limits::Site>,
    alternative: Option<Alternative>,
}

struct CursorField {
    receiver: LocalId,
    entry: usize,
    returns: Vec<(SiteId, [Bool; 2])>,
}

impl CursorField {
    fn stalled_return(
        &self,
        mut impossible: impl FnMut(&Bool, SiteId) -> Result<bool>,
    ) -> Result<Option<SiteId>> {
        let mut increasing = true;
        let mut decreasing = true;
        for (site, [non_increase, non_decrease]) in &self.returns {
            increasing = increasing && impossible(non_increase, *site)?;
            decreasing = decreasing && impossible(non_decrease, *site)?;
            if !increasing && !decreasing {
                return Ok(Some(*site));
            }
        }
        Ok(None)
    }
}

fn check_with_budget(
    body: &Body,
    declaration: &Span,
    trace: Option<&str>,
    budget: u32,
    cursors: &[crate::termination::CursorLoop],
) -> Result<Vec<bool>> {
    let fp = Fixedpoint::new();
    let mut params = Params::new();
    params.set_symbol("engine", "spacer");
    let int = Sort::int();
    let observations = Observations::new(body);
    let initial = State::initial(body);
    let mut entry_history = vec![Int::from_i64(-1); observations.width];
    let mut steps = std::collections::BTreeMap::new();
    for cursor in cursors {
        let (receiver, _) = body.locals.iter().next().unwrap();
        for &(index, _) in &cursor.counters {
            steps.entry(index).or_insert_with(|| {
                let slot = entry_history.len();
                entry_history.push(initial.fields[receiver][index].clone());
                CursorField {
                    receiver,
                    entry: slot,
                    returns: Vec::new(),
                }
            });
        }
    }
    let domain = vec![&int; initial.values().count() + entry_history.len() + 1];
    let mut blocks = ArenaMap::new();
    for (n, (id, _)) in body.blocks.iter().enumerate() {
        let block = FuncDecl::new(format!("block{n}"), &domain, &Sort::bool());
        fp.register_relation(&block);
        blocks.insert(id, block);
    }
    // A Bytes slot represents its length. Parameters range over all inputs,
    // including lengths too large for any test machine to allocate.
    let mut locals: Vec<_> = initial.values().cloned().collect();
    // A symbolic upper bound lets Spacer infer invariants without unrolling
    // loops to usize::MAX. A failure at a smaller width proves nothing about
    // the host, so retry those queries with the actual target bound.
    let max = Int::fresh_const("max");
    let cross32 = crate::adr_0069_compilation_targets::current().bits == 32;
    let max64 = if cross32 {
        Int::from_u64(u64::MAX)
    } else {
        max.clone()
    };
    let wide = |ty: Ty| {
        cross32
            && matches!(
                ty,
                Ty::U64
                    | Ty::I64
                    | Ty::Result(ResultShape::Scalar(Scalar::U64 | Scalar::I64), _)
                    | Ty::SelectedField(Scalar::U64 | Scalar::I64, _)
                    | Ty::Union(_)
                    | Ty::Result(ResultShape::Union(_), _)
            )
    };
    let mut bounds = initial
        .locals
        .iter()
        .map(|(id, n)| {
            fits(
                n,
                if wide(body.locals[id].0) {
                    &max64
                } else {
                    &max
                },
            )
        })
        .collect::<Vec<_>>();
    bounds.extend(
        initial
            .fields
            .values()
            .flatten()
            .map(|n| fits(n, if cross32 { &max64 } else { &max })),
    );
    bounds.extend(initial.utf8_lengths.values().map(|n| n.eq(-1)));
    // A branch such as flag != true && flag != false has no witness.
    // The reachability query must not invent an out-of-range parameter.
    let max8 = Int::from_u64(u8::MAX.into());
    let max32 = Int::from_u64(u32::MAX.into());
    let scalar_range = |ty, n: &Int| match ty {
        Ty::Enum(id) => Some(Bool::and(&[n.ge(0), n.lt(id.variants as u64)])),
        Ty::Bool => Some(Bool::and(&[n.ge(0), n.le(1)])),
        Ty::U8 => Some(fits(n, &max8)),
        Ty::U32 => Some(fits(n, &max32)),
        Ty::U64 | Ty::I64 if cross32 => Some(fits(n, &max64)),
        _ => None,
    };
    bounds.extend(
        body.locals
            .iter()
            .filter_map(|(id, l)| scalar_range(l.0, &initial[id])),
    );
    // Keep fixed array lengths symbolic too. A concrete capacity can
    // cause Spacer to unroll the whole loop. The symbolic word must
    // still fit each usize literal, or i < 10 can overflow i + 1 at 3.
    let mut largest = 1;
    let mut fixed_arrays = Vec::new();
    let mut target_bounds = Vec::new();
    for inst in body.blocks.values().flat_map(|b| &b.instructions) {
        match inst.op {
            // Small symbolic words help Spacer find loop invariants, but
            // can overflow even a bounded multiply. Keep the word symbolic
            // above the smallest supported width for such functions.
            Op::Binary(Binary::Mul, ..) if body.locals[inst.dest].0 == Ty::Usize => {
                largest = largest.max(u32::MAX as usize);
            }
            Op::Constant(n) if body.locals[inst.dest].0 == Ty::Usize => largest = largest.max(n),
            Op::Bytes(ref bytes) => largest = largest.max(bytes.len()),
            Op::SliceLiteral(ref parts) => largest = largest.max(parts.len()),
            Op::Array(_, n) => {
                fixed_arrays.push(inst.dest);
                target_bounds.push(initial[inst.dest].eq(Int::from_u64(n as u64)));
            }
            _ => {}
        }
    }
    target_bounds.push(max.eq(Int::from_u64(
        crate::adr_0069_compilation_targets::maximum() as u64,
    )));
    let target_bounds = Bool::and(&target_bounds);
    bounds.push(max.ge(Int::from_u64(largest as u64)));
    let inputs = Bool::and(&bounds);
    locals.push(max.clone());
    rule(
        &fp,
        &locals,
        &inputs,
        &at(&blocks[body.entry], &initial, &entry_history, &max),
    );

    let prior = (0..entry_history.len())
        .map(|_| Int::fresh_const("observed"))
        .collect::<Vec<_>>();
    locals.extend_from_slice(&prior);
    let mut fixed_slice_end = false;
    let mut checks = Vec::new();
    let mut forwarding = Vec::new();
    for (id, block) in body.blocks.iter() {
        let mut state = initial.clone();
        let mut vars = locals.clone();
        let mut history = prior.clone();
        let mut path = at(&blocks[id], &state, &history, &max);
        let mut valid = Vec::new();
        for inst in &block.instructions {
            // The solver represents an error by -1. Zero is a valid count,
            // even for an empty slice. Only a successful extraction can
            // turn a result into a nonnegative scalar.
            let upper = if wide(body.locals[inst.dest].0) {
                &max64
            } else if body.locals[inst.dest].0 == Ty::U32 {
                &max32
            } else if body.locals[inst.dest].0 == Ty::U8 {
                &max8
            } else {
                &max
            };
            let result = if matches!(inst.op, Op::Failure(_))
                || matches!(body.locals[inst.dest].0, Ty::Error(_))
            {
                Int::from_i64(-1)
            } else if let Op::LoadRef(id) = inst.op
                && matches!(body.locals[id].0, Ty::SelectedField(..))
            {
                // A live field loan rules out intervening writes through other names.
                state[id].clone()
            } else {
                value(body, inst, &state, &mut vars, upper)
            };
            if let Op::AssumeLimit(value, ref bound) = inst.op {
                path = Bool::and(&[
                    path,
                    satisfies(&state[value], bound, |id| state[id].clone()),
                ]);
            }
            if let Some(message) = requirement(body, inst) {
                let safe = match &inst.op {
                    Op::CheckDecrease(pairs) => decreases(&state, pairs.iter().copied()),
                    Op::CheckProgress(counters) => decreases(
                        &state,
                        counters.iter().map(|c| {
                            if c.increasing {
                                (c.after, c.before)
                            } else {
                                (c.before, c.after)
                            }
                        }),
                    ),
                    Op::CheckLimit(value, bound) | Op::CheckRead(value, bound) => {
                        let n = &state[*value];
                        let satisfied = satisfies(n, bound, |id| state[id].clone());
                        if matches!(body.locals[*value].0, Ty::Result(..)) {
                            fits(n, &max).implies(&satisfied)
                        } else {
                            satisfied
                        }
                    }
                    Op::Binary(Binary::Div | Binary::Rem, _, divisor) => state[*divisor].gt(0),
                    Op::Convert(Conversion::ToInt, x) => {
                        state[*x].lt(Ty::Int.sign_bit().unwrap() as u64)
                    }
                    Op::Bits(Bits::Left | Bits::Right, x, count) => {
                        state[*count].lt(body.locals[*x].0.unsigned_bits().unwrap() as i64)
                    }
                    Op::Slice(array, start, end) => {
                        if fixed_arrays.contains(array)
                            && state[*end].as_u64().is_some_and(|n| n > 0)
                        {
                            fixed_slice_end = true;
                        }
                        Bool::and(&[
                            state[*start].ge(0),
                            state[*start].le(&state[*end]),
                            state[*end].le(&state[*array]),
                        ])
                    }
                    Op::ByteRef(bytes, ByteIndex::First) => state[*bytes].gt(0),
                    Op::Index(array, i)
                    | Op::ByteRef(array, ByteIndex::At(i))
                    | Op::Store(array, i, _) => {
                        Bool::and(&[state[*i].ge(0), state[*i].lt(&state[body.storage(*array)])])
                    }
                    _ => fits(&result, upper),
                };
                let violation = Bool::fresh_const("violation");
                let target = Bool::fresh_const("target");
                fp.register_relation(&violation.decl());
                fp.register_relation(&target.decl());
                let bad = Bool::and(&[&path, &safe.not()]);
                rule(&fp, &vars, &bad, &violation);
                rule(&fp, &vars, &Bool::and(&[&bad, &target_bounds]), &target);
                let alternative = match (&inst.op, block.instructions.last().map(|i| &i.op)) {
                    (Op::CheckProgress(counters), _) => {
                        let step = Bool::and(&[&path, &target_bounds]);
                        Some(Alternative::Repetition(repeated_counters(
                            &fp,
                            checks.len(),
                            &vars,
                            &step,
                            &state,
                            counters,
                        )))
                    }
                    // A mutual tail transfer can defer strict progress to a peer.
                    (Op::CheckDecrease(pairs), Some(Op::Call(Target::Tail(_), ..))) => {
                        let changed = Bool::or(
                            &pairs
                                .iter()
                                .map(|&(a, b)| state[a].ne(&state[b]))
                                .collect::<Vec<_>>(),
                        );
                        let goal = Bool::fresh_const("increase");
                        fp.register_relation(&goal.decl());
                        rule(
                            &fp,
                            &vars,
                            &Bool::and(&[&bad, &target_bounds, &changed]),
                            &goal,
                        );
                        let slot = forwarding.len();
                        forwarding.push(false);
                        Some(Alternative::NonIncreasing(slot, goal))
                    }
                    _ => None,
                };
                // The second proof must see every iteration, including
                // steps where the first proof's tuple increases.
                if !matches!(alternative, Some(Alternative::Repetition(_))) {
                    valid.push(safe);
                }
                checks.push(Obligation {
                    violation,
                    target,
                    span: body.sites[inst.site].clone(),
                    message,
                    read_contract: matches!(inst.op, Op::CheckRead(..)),
                    limit: body.limit_sites.get(inst.dest),
                    alternative,
                });
            }
            if matches!(
                inst.op,
                Op::Bits(..)
                    | Op::Field(..)
                    | Op::Utf8Offset(_)
                    | Op::Utf8Incomplete(_)
                    | Op::PanicCode(_)
                    | Op::FieldView(..)
                    | Op::BufferView(_)
                    | Op::Index(..)
                    | Op::LoadRef(_)
                    | Op::OpenFile { .. }
                    | Op::LendFile(_)
                    | Op::CloseFile(..)
                    | Op::FileAppend(..)
                    | Op::SyncFile(..)
                    | Op::Write(_, _)
                    | Op::ForgetCounter
            ) || matches!(
                inst.op,
                Op::Payload(_) | Op::ReadSuccess(_) | Op::UnwrapError(..)
            ) && !matches!(
                body.locals[inst.dest].0,
                Ty::Result(..) | Ty::Error(_) | Ty::BorrowedError(_)
            ) {
                path = Bool::and(&[path, fits(&result, upper)]);
            }
            if matches!(
                inst.op,
                Op::Read(_)
                    | Op::FileRead(..)
                    | Op::Rust(..)
                    | Op::FileAppendSome(..)
                    | Op::GetByte(..)
                    | Op::Part(..)
                    | Op::BoundLength
                    | Op::FindText(..)
                    | Op::SliceText(..)
                    | Op::Utf8(_)
                    | Op::BoundCall(..)
                    | Op::Comptime(..)
                    | Op::Call(..)
            ) {
                let mut ok = fits(&result, upper);
                match &inst.op {
                    Op::SliceText(text, a, b) => {
                        ok = Bool::and(&[
                            ok,
                            state[*a].le(&state[*b]),
                            state[*b].le(&state[*text]),
                            result.eq(&state[*b] - &state[*a]),
                        ])
                    }
                    Op::FindText(text, pattern) => {
                        ok = Bool::and(&[ok, result.eq(&state[*pattern]), result.le(&state[*text])])
                    }
                    Op::Utf8(bytes) => ok = Bool::and(&[ok, result.eq(&state[*bytes])]),
                    // A nonnegative payload records the successful access
                    // at this point, even when moved or mapped before use.
                    Op::GetByte(bytes, index) => {
                        ok = Bool::and(&[ok, state[*index].lt(&state[*bytes])])
                    }
                    Op::Read(into) | Op::FileRead(.., into) | Op::FileAppendSome(_, into) => {
                        ok = Bool::and(&[ok, result.le(&state[*into])])
                    }
                    Op::Call(_, _, Some(bound)) => {
                        ok = Bool::and(&[ok, satisfies(&result, bound, |id| state[id].clone())])
                    }
                    _ => {}
                }
                if matches!(body.locals[inst.dest].0, Ty::Result(..) | Ty::Optional(_)) {
                    ok = Bool::or(&[ok, result.eq(-1)]);
                }
                path = Bool::and(&[path, ok]);
            }
            if let Some(range) = scalar_range(body.locals[inst.dest].0, &result) {
                path = Bool::and(&[path, range]);
            }
            if let Op::Binary(op @ (Binary::Div | Binary::Rem), a, b) = inst.op {
                let (x, y) = (&state[a], &state[b]);
                let bound = if op == Binary::Rem {
                    result.lt(y)
                } else {
                    Bool::and(&[
                        y.eq(1).implies(result.eq(x)),
                        Bool::and(&[x.gt(0), y.gt(1)]).implies(result.lt(x)),
                        x.lt(y).iff(result.eq(0)),
                    ])
                };
                path = Bool::and(&[path, result.ge(0), result.le(x), bound]);
            }
            if let Op::Bits(Bits::And, a, b) = inst.op {
                path = Bool::and(&[path, result.le(&state[a]), result.le(&state[b])]);
            }
            if let Op::Utf8Offset(error) = inst.op
                && let Some(length) = state.utf8_lengths.get(error)
            {
                path = Bool::and(&[path, length.ge(0).implies(result.lt(length))]);
            }
            observations.observe(inst, &result, &state, &mut history, &mut path);
            state.assign(body, inst, result, &mut vars);
        }
        // Diagnose independent sites together. A successor can only
        // execute after every operation in this block succeeded.
        valid.push(path);
        let path = Bool::and(&valid);
        // A single field must move in one direction on every Some return.
        // An absent view and an error are -1. Only a byte uses 256 for None.
        if let Exit::Return(Some(value)) = block.exit {
            for (&index, field) in &mut steps {
                let before = &prior[field.entry];
                let after = &state.fields[field.receiver][index];
                let some = match body.locals[value].0 {
                    Ty::Optional(OptionItem::View(_)) => state[value].ge(0),
                    _ => fits(&state[value], &max8),
                };
                let stalled = [after.le(before), after.ge(before)].map(|wrong| {
                    let goal = Bool::fresh_const("stalled");
                    fp.register_relation(&goal.decl());
                    let bad = Bool::and(&[&path, &target_bounds, &some, &wrong]);
                    rule(&fp, &vars, &bad, &goal);
                    goal
                });
                field.returns.push((block.site, stalled));
            }
        }
        // A successful ? can extract a different record on each iteration.
        // Its fields have no relation to the previous contents of this slot.
        if let Exit::Propagate { dest, .. } = block.exit
            && let Some(fields) = state.fields.get_mut(dest)
        {
            for field in fields {
                *field = Int::fresh_const("payload_field");
                vars.push(field.clone());
            }
        }
        let edge = |target: BlockId, guard: &Bool, values: &State| {
            rule(
                &fp,
                &vars,
                guard,
                &at(&blocks[target], values, &history, &max),
            );
        };
        match block.exit {
            Exit::Branch { test, yes, no } => {
                let condition = state[test].ne(0);
                edge(yes, &Bool::and(&[&path, &condition]), &state);
                edge(no, &Bool::and(&[&path, &condition.not()]), &state);
            }
            Exit::Jump(target) => edge(target, &path, &state),
            Exit::Propagate {
                result,
                dest,
                success,
                failure,
            } => {
                // A failed operation can resume at a local attempt. No
                // success count or other payload survives on that edge.
                let mut failed = state.clone();
                failed.locals.insert(result, Int::from_i64(-1));
                edge(failure, &path, &failed);
                state.locals.insert(dest, state[result].clone());
                if let Some(length) = state.utf8_lengths.get_mut(dest) {
                    *length = Int::from_i64(-1);
                }
                // Extracting Ok(Err(Overflow)) succeeds. Only a scalar
                // payload establishes that the mathematical sum fits.
                let ok = if matches!(body.locals[dest].0, Ty::Result(..) | Ty::Union(_)) {
                    path
                } else {
                    let range = scalar_range(body.locals[dest].0, &state[dest])
                        .unwrap_or_else(|| fits(&state[dest], &max));
                    Bool::and(&[path, range])
                };
                edge(success, &ok, &state);
            }
            Exit::Diverge | Exit::Return(_) => {}
        }
    }
    // All queries for this graph use one fresh context.
    let remaining = || budget.saturating_sub(work(fp.get_statistics()));
    let mut query = |goal: &Bool, span: &Span, mode: &str| -> Result<SatResult> {
        let remaining = remaining();
        // Z3 interprets a zero resource limit as unlimited.
        if remaining == 0 {
            return Ok(SatResult::Unknown);
        }
        params.set_u32("rlimit", remaining);
        fp.set_params(&params)
            .map_err(|e| Error::new(span.clone(), e.to_string()))?;
        let start = Instant::now();
        let result = fp.query(goal);
        if let Some(name) = trace {
            eprintln!(
                "proof {name} bytes {span:?} {mode} {result:?} {:?} work {}",
                start.elapsed(),
                work(fp.get_statistics())
            );
        }
        Ok(result)
    };
    let mut results = std::collections::BTreeMap::new();
    'caller: for cursor in cursors {
        let mut failure = None;
        for (index, field) in &cursor.counters {
            if let std::collections::btree_map::Entry::Vacant(slot) = results.entry(*index) {
                slot.insert(steps[index].stalled_return(|goal, site| {
                    Ok(query(goal, &body.sites[site], "cursor progress")? == SatResult::Unsat)
                })?);
            }
            let Some(site) = results[index] else {
                continue 'caller;
            };
            failure = Some((site, field));
        }
        let (site, field) = failure.unwrap();
        return Err(Error::new(
            body.sites[site].clone(),
            format!("cannot prove cursor progress for `{field}` on every Some return"),
        )
        .related(cursor.header.clone(), "this loop can request another item"));
    }
    for (head, event) in body.event_loops.iter() {
        let Some((id, owner)) = &event.owner else {
            continue;
        };
        let reachable = |id| {
            let goal = Bool::fresh_const("reachable");
            fp.register_relation(&goal.decl());
            let here = at(&blocks[id], &initial, &prior, &max);
            rule(&fp, &locals, &Bool::and(&[&here, &target_bounds]), &goal);
            goal
        };
        // Query the continuation itself, including every break, loop
        // back edge and guard on the way to this particular loop.
        let after = reachable(event.after);
        if query(&after, &event.site, "event loop exit")? == SatResult::Sat {
            continue;
        }
        let entry = reachable(head);
        if query(&entry, &event.site, "event loop entry")? == SatResult::Unsat {
            continue;
        }
        let action = crate::adr_0046_never::handoff(body.locals[*id].0);
        return Err(Error::new(
            event.site.clone(),
            format!("{action}, cannot establish a reachable break"),
        )
        .related(
            owner.clone(),
            "owner acquired here, deferred cleanup cannot run after handoff",
        ));
    }
    // Acyclic graphs do not need loop invariants. Use the actual array
    // lengths and target width directly, including for diagnostics.
    let symbolic = !body.repeated_blocks().is_empty();
    if checks.len() > 1 {
        let site = &body.sites[body.blocks[body.entry].site];
        // A symbolic array can be shorter than a constant slice end. Query
        // the declared lengths first in that case. A loop bounded by a read
        // count still needs symbolic lengths to avoid unrolling the buffer.
        if symbolic && !fixed_slice_end {
            let any = Bool::or(&checks.iter().map(|c| &c.violation).collect::<Vec<_>>());
            if query(&any, site, "combined")? == SatResult::Unsat {
                return Ok(forwarding);
            }
        }
        // Without arrays, retrying at full word width can exhaust the budget
        // before we identify the failing operation.
        if !symbolic || !fixed_arrays.is_empty() {
            let any = Bool::or(&checks.iter().map(|c| &c.target).collect::<Vec<_>>());
            if query(&any, site, "combined target")? == SatResult::Unsat {
                return Ok(forwarding);
            }
        }
    }
    // A failed tuple comparison can force expensive individual queries
    // for otherwise safe arithmetic. Discharge those sites together.
    if checks
        .iter()
        .any(|check| matches!(check.alternative, Some(Alternative::Repetition(_))))
    {
        let arithmetic = checks
            .iter()
            .filter(|check| check.alternative.is_none())
            .map(|check| &check.violation)
            .collect::<Vec<_>>();
        if arithmetic.len() > 1
            && query(
                &Bool::or(&arithmetic),
                &body.sites[body.blocks[body.entry].site],
                "loop arithmetic",
            )? == SatResult::Unsat
        {
            checks.retain(|check| check.alternative.is_some());
        }
    }
    // A loop body can have an earlier block number than its guard's
    // right operand. Diagnose inner expressions before their consumers.
    checks.sort_by_key(|check| check.span.end);
    let mut errors = vec![];
    for check in checks {
        let span = check.span;
        let message = check.message;
        if symbolic
            && !matches!(check.alternative, Some(Alternative::Repetition(_)))
            && query(&check.violation, &span, "symbolic")? == SatResult::Unsat
        {
            continue;
        }
        let mut result = query(&check.target, &span, "target")?;
        if result == SatResult::Sat {
            match check.alternative {
                Some(Alternative::Repetition(goal)) => {
                    result = query(&goal, &span, "counter repetition")?;
                }
                Some(Alternative::NonIncreasing(slot, goal)) => {
                    result = query(&goal, &span, "tuple increase")?;
                    if result == SatResult::Unsat {
                        forwarding[slot] = true;
                        continue;
                    }
                }
                None => {}
            }
        }
        let mut error = match result {
            SatResult::Unsat => continue,
            SatResult::Sat => Error::new(span, message),
            SatResult::Unknown => {
                let reason = if remaining() == 0 {
                    "function proof budget exhausted"
                } else {
                    "solver returned unknown"
                };
                Error::new(
                    span,
                    format!("inconclusive safety check ({reason}): {message}"),
                )
            }
        };
        if let Some(site) = check.limit {
            error = error.related(site.declaration.clone(), site.requirement.clone());
            if let Some(definition) = &site.definition {
                error = error.related(definition.clone(), "bound defined here");
            }
        }
        if check.read_contract {
            error = error.related(
                declaration.clone(),
                "this declaration promises a bound on the read count",
            );
        }
        errors.push(error);
        if result == SatResult::Unknown {
            break;
        }
    }
    Error::combine(errors).map_or(Ok(forwarding), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_error_offset_is_bounded_by_the_selected_input() {
        let source = r#"
            fn badByte(data: Bytes, other: Bytes) -> u8 {
                let checked = utf8(data);
                match move checked {
                    Ok(_) => 0u8,
                    Err(e) => data[e.offset()],
                }
            }
        "#;
        let shorter = source.replace(
            "utf8(data)",
            "if data.len() < other.len() { utf8(data) } else { utf8(other) }",
        );
        for valid in [source, &shorter] {
            crate::compiler::compile(valid).unwrap();
            crate::compiler::compile(&valid.replace("move checked", "&checked")).unwrap();
        }
        for invalid in [
            source.replace("data[e.offset()]", "other[e.offset()]"),
            shorter.replace("data.len() < other.len()", "other.len() == 0"),
            source.replace("utf8(data)", "check(other)")
                + "fn check(b: Bytes) -> Result<&str, Utf8Error> from b { utf8(b) }",
        ] {
            let error = crate::compiler::compile(&invalid)
                .err()
                .expect("unrelated offset");
            assert!(
                error.message.contains("cannot prove the byte index"),
                "{error:?}"
            );
        }
    }

    #[test]
    fn target_proofs_agree_with_fixed_array_bounds_on_both_branches() {
        for size in 1..=4 {
            for index in 0..=5 {
                let source = format!(
                    "fn update(flag: Bool) -> u8 {{
                         let mut data = [0u8; {size}];
                         if flag {{ data[{index}] = 1u8; }} else {{ data[0] = 2u8; }}
                         data[0]
                     }}"
                );
                let error = crate::compiler::compile(&source).err();
                if index < size {
                    assert!(error.is_none(), "{source} {error:?}");
                } else {
                    let error = error.expect("the first branch writes outside the array");
                    assert!(
                        error.message.contains("cannot prove the byte index"),
                        "{error:?}"
                    );
                    assert_eq!(&source[error.span], format!("data[{index}]"));
                }
            }
        }
    }

    #[test]
    fn target_proofs_identify_the_short_array_in_a_loop() {
        let source = "fn fill() -> u8 {
            let mut left = [0u8; 8];
            let mut right = [0u8; 8];
            let mut i = 0;
            while i < 8 {
                left[i] = 1u8;
                right[i] = left[i];
                i += 1;
            }
            right[0]
        }";
        crate::compiler::compile(source).unwrap();
        let short = source.replace("right = [0u8; 8]", "right = [0u8; 7]");
        let error = crate::compiler::compile(&short).err().unwrap();
        assert_eq!(&short[error.span], "right[i]");
        assert!(error.message.contains("cannot prove the byte index"));
        assert!(!error.message.contains("inconclusive"));
    }

    #[test]
    fn fixed_slice_after_a_loop_requires_both_bounds_and_progress() {
        let source = "fn fill() -> u8 {
            let mut data = [0u8; 8];
            let mut i = 0;
            while i < 8 {
                data[i] = 1u8;
                i += 1;
            }
            let part = &data[0..8];
            part[0]
        }";
        crate::compiler::compile(source).unwrap();
        let long = source.replace("0..8", "0..9");
        let error = crate::compiler::compile(&long).err().unwrap();
        assert_eq!(&long[error.span], "&data[0..9]");
        assert!(error.message.contains("cannot prove the slice range"));

        let stalled = source.replace("i += 1;", "i += 0;");
        let error = crate::compiler::compile(&stalled).err().unwrap();
        assert_eq!(&stalled[error.span], "i < 8");
        assert!(error.message.contains("cannot prove loop progress"));
    }

    #[test]
    fn loop_progress_exhaustion_does_not_report_a_proven_cycle() {
        let source = include_str!("../tests/programs/loop-progress.alu");
        let graph = crate::compiler::lower_source(source).unwrap();
        let err = check_with_budget(
            &graph.functions[0].body,
            &graph.signatures[0].span,
            None,
            0,
            &[],
        )
        .unwrap_err();
        assert_eq!(&source[err.span], "i < line.len()");
        assert!(err.message.contains("inconclusive safety check"));
        assert!(err.message.contains("loop progress"));
    }

    #[test]
    fn exhausted_budget_identifies_the_unproved_operation() {
        let source = "fn sum() -> usize { 1 + 2 + 3 }";
        let program = crate::compiler::compile(source).unwrap();
        for budget in [0, 1] {
            let error = z3::with_z3_config(&z3::Config::new(), || {
                check_with_budget(
                    &program.bodies[0],
                    &program.signatures[0].span,
                    None,
                    budget,
                    &[],
                )
            })
            .unwrap_err();
            assert_eq!(&source[error.span.clone()], "1 + 2");
            assert!(error.message.contains("inconclusive safety check"));
            assert!(
                error.message.contains("function proof budget exhausted"),
                "{error:?}"
            );
            assert!(error.message.contains("cannot prove the sum fits usize"));
        }
    }
}
