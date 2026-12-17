#[cfg(test)]
mod reference;

use crate::{
    adr_0023_mixed_field_borrows::Event,
    adr_0024_permission_aliases::Source,
    adr_0053_conditional_borrows::{Conditions, choice},
    adr_0054_borrow_conditions::Proofs,
    adr_0055_disjoint_borrows::{Region, Write},
    data::*,
    diagnostic::{Error, Result},
};
use la_arena::ArenaMap;
use std::collections::{BTreeMap, BTreeSet};

// Each view may point into several owners after a join. An invalidating
// access matters only if a later use can still reach that loan.
#[derive(Clone)]
struct Loan {
    // A caller cannot recover access to the original exclusive argument
    // by keeping only a shared reborrow of one of the returned slices.
    reserved: bool,
    origin: Span,
    when: Conditions,
    region: Option<Region>,
    conflicts: BTreeMap<(usize, usize), Conflict>,
}

#[derive(Clone)]
struct Conflict {
    when: Conditions,
    overlap: Option<(Region, Write)>,
}

fn borrowed_data(body: &Body, owner: LocalId) -> &'static str {
    match body.locals[owner].0.storage().map(|s| s.view) {
        Some(crate::data::View::Records(_)) => "items",
        _ => "bytes",
    }
}

impl Loan {
    fn record(&mut self, site: &Span, conflict: Conflict) -> bool {
        let key = (site.start, site.end);
        if let Some(old) = self.conflicts.get_mut(&key) {
            let changed = old.when.merge(&conflict.when);
            if old.overlap.is_some() && old.overlap != conflict.overlap {
                old.overlap = None;
                return true;
            }
            changed
        } else {
            self.conflicts.insert(key, conflict);
            true
        }
    }

    fn use_at(
        &mut self,
        span: &Span,
        body: &Body,
        proofs: &mut Proofs,
        owner: LocalId,
        held: Option<Place>,
        aliases: &crate::aliases::Aliases,
    ) -> Result<()> {
        for ((start, end), conflict) in std::mem::take(&mut self.conflicts) {
            let error = if let Some(place) = held {
                let name = if let Some(i) = place.field {
                    match body.locals[place.local].0 {
                        Ty::ResultPair(_) => format!("result {} of the pair", i + 1),
                        ty => {
                            let r = ty.record().unwrap();
                            format!("field `{}`", aliases.records.get(r).fields[i].name)
                        }
                    }
                } else {
                    "the whole struct".to_owned()
                };
                Error::new(start..end, format!("conflicting borrow of {name}"))
                    .related(span.clone(), "this use still needs the borrow")
            } else {
                let what = borrowed_data(body, owner);
                Error::new(
                    start..end,
                    format!("exclusive access would invalidate borrowed {what}"),
                )
                .related(span.clone(), format!("this use still needs the {what}"))
            }
            .related(self.origin.clone(), "borrow starts here");
            let error = match body.binding_sites.get(body.array_owner(owner)) {
                Some(site) => error.related(site.clone(), "owner declared here"),
                None => error,
            };
            proofs.exclude(body, &conflict.when, conflict.overlap.as_ref(), error)?;
        }
        Ok(())
    }
}
// Different slices of one array can reach the same result. Keep a
// separate loan per range-producing instruction. The number of such
// sites stays fixed on a loop back edge.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Origin {
    owner: Place,
    site: LocalId,
}

impl Origin {
    fn new(owner: LocalId, site: LocalId) -> Self {
        Self {
            owner: Place::whole(owner),
            site,
        }
    }
}

type Loans = BTreeMap<(Place, Origin), Loan>;

#[derive(Clone, Default)]
struct Flow {
    when: Conditions,
    loans: Loans,
}

impl Flow {
    fn forget(&mut self, local: LocalId) {
        self.when.forget(local);
        for loan in self.loans.values_mut() {
            loan.when.forget(local);
            for conflict in loan.conflicts.values_mut() {
                conflict.when.forget(local);
            }
        }
    }

    fn assume(&mut self, guard: (LocalId, bool)) -> bool {
        if !self.when.assume(guard) {
            return false;
        }
        self.loans.retain(|_, loan| {
            loan.conflicts.retain(|_, c| c.when.assume(guard));
            loan.when.assume(guard)
        });
        true
    }

    fn merge(&mut self, other: &Self) -> bool {
        let mut changed = self.when.merge(&other.when);
        for (&key, loan) in &other.loans {
            changed |= merge_loan(&mut self.loans, key, loan);
        }
        changed
    }
}

fn merge_loan(loans: &mut Loans, key: (Place, Origin), incoming: &Loan) -> bool {
    let Some(old) = loans.get_mut(&key) else {
        loans.insert(key, incoming.clone());
        return true;
    };
    let mut changed = old.when.merge(&incoming.when);
    if incoming.reserved && !old.reserved {
        old.reserved = true;
        changed = true;
    }
    if old.region.is_some() && old.region != incoming.region {
        old.region = None;
        changed = true;
    }
    for (&(start, end), conflict) in &incoming.conflicts {
        if old.record(&(start..end), conflict.clone()) {
            old.origin = incoming.origin.clone();
            changed = true;
        }
    }
    changed
}

// Keep the backward pass and the forward conflict check in agreement.
// Field selection can narrow these inputs during the forward pass.
fn view_inputs<'a>(body: &'a Body, op: &'a Op) -> impl Iterator<Item = LocalId> + 'a {
    // A bound callback can run after any write through an ordinary
    // argument. Read its captured views at the same point as the call.
    // They never supply a return source, which refers to explicit inputs.
    let providers = match op {
        Op::Call(Target::Function(call), ..) => call.providers.as_slice(),
        _ => &[],
    };
    let bound = providers.iter().flat_map(|provider| match *provider {
        crate::effects::Provider::Parameter(_) => &[][..],
        crate::effects::Provider::Local(slot) => body.installations[slot].captures.as_slice(),
    });
    direct_inputs(op).chain(
        bound
            .copied()
            .filter(|&id| body.locals[id].0.borrowed_view()),
    )
}

fn direct_inputs(op: &Op) -> impl Iterator<Item = LocalId> + '_ {
    let inputs: &[LocalId] = match op {
        Op::Call(_, args, _) | Op::Rust(_, args) | Op::SliceLiteral(args) | Op::Record(args) => {
            args
        }
        Op::Pair(args) | Op::Recovery(args) => args,
        Op::MatchesPath(x, y)
        | Op::FindText(x, y)
        | Op::Append {
            buffer: Place {
                local: y,
                field: None,
            },
            bytes: x,
            ..
        } => {
            return std::slice::from_ref(x).iter().copied().chain(Some(*y));
        }
        Op::LendFields(x, _)
        | Op::BufferView(x)
        | Op::Clear(Place {
            local: x,
            field: None,
        })
        | Op::Field(x, _)
        | Op::FieldAddress(x, _)
        | Op::FieldView(x, _)
        | Op::Part(x, _)
        | Op::Concat(x, _)
        | Op::Slice(x, ..)
        | Op::ByteRef(x, _)
        | Op::LoadRef(x)
        | Op::StoreRef(x, _)
        | Op::GetByte(x, _)
        | Op::Index(x, _)
        | Op::Read(x)
        | Op::FileRead(.., x)
        | Op::Take(x)
        | Op::SliceText(x, ..)
        | Op::Utf8(x)
        | Op::Ok(x)
        | Op::EnumError(x, _)
        | Op::ScalarError(x, _)
        | Op::WrapError(x, _)
        | Op::ReadSuccess(x)
        | Op::Payload(x)
        | Op::UnwrapError(x, _)
        | Op::SnapshotLimit(x)
        | Op::Copy(x)
        | Op::Len(x)
        | Op::OpenFile { path: x, .. }
        | Op::FileAppend(_, x)
        | Op::FileAppendSome(_, x)
        | Op::Write(_, x)
        | Op::CheckPredicate(x, ..)
        | Op::Store(x, ..)
        | Op::CheckLive(x)
        | Op::Append { bytes: x, .. } => std::slice::from_ref(x),
        _ => &[],
    };
    inputs.iter().copied().chain(None)
}

// A loan needs to cross an edge only if some path reads the view
// before its next definition. Keep all fields of a live record.
fn live_views(body: &Body) -> ArenaMap<BlockId, BTreeSet<LocalId>> {
    let mut live = ArenaMap::<BlockId, BTreeSet<LocalId>>::new();
    loop {
        let mut changed = false;
        for (id, block) in body.blocks.iter().rev() {
            let mut needed = BTreeSet::new();
            for next in block.exit.successors() {
                if let Some(inputs) = live.get(next) {
                    needed.extend(inputs);
                }
            }
            match block.exit {
                Exit::Return(Some(x)) | Exit::Propagate { result: x, .. } => {
                    needed.insert(x);
                }
                _ => {}
            }
            for inst in block.instructions.iter().rev() {
                needed.remove(&inst.dest);
                needed.extend(body.held.via(inst.dest));
                if let Op::CheckEscape(view, _) = inst.op {
                    needed.insert(view);
                }
                if let Op::CheckLive(alias) = inst.op
                    && body.borrowed_buffers.get(alias).is_some()
                {
                    needed.remove(&alias);
                    continue;
                }
                needed.extend(view_inputs(body, &inst.op).filter(|&x| {
                    let ty = body.locals[x].0;
                    ty.borrowed_view()
                        || body.borrowed_buffers.get(x).is_some()
                        || matches!(
                            ty,
                            Ty::ByteArray | Ty::SlicePair | Ty::ByteRef(_) | Ty::SelectedField(..)
                        )
                }));
            }
            if live.get(id) != Some(&needed) {
                live.insert(id, needed);
                changed = true;
            }
        }
        if !changed {
            return live;
        }
    }
}

fn storage_field(body: &Body, aliases: &crate::aliases::Aliases, place: Place) -> bool {
    let Some(i) = place.field else {
        return false;
    };
    let Some(record) = body.locals[place.local].0.record() else {
        return false;
    };
    aliases.records.get(record).fields[i].ty.holds_buffer()
}

fn transfer(
    flow: &mut Flow,
    inst: &Instruction,
    body: &Body,
    from: &[Source],
    proofs: &mut Proofs,
    aliases: &crate::aliases::Aliases,
) -> Result<()> {
    if body.locals[inst.dest].0 == Ty::Bool {
        flow.forget(inst.dest);
    }
    let loans = &mut flow.loans;
    if let Op::CheckEscape(view, owner) = inst.op
        && let Some((_, loan)) = loans
            .iter()
            .find(|((p, root), _)| p.local == view && root.owner.local == owner)
    {
        return Err(Error::new(
            body.sites[inst.site].clone(),
            "borrowed bytes would outlive the array in this branch",
        )
        .related(loan.origin.clone(), "borrow starts here"));
    }
    let ty = body.locals[inst.dest].0;
    let selected = |ty| {
        matches!(
            ty,
            Ty::SelectedStorage(_, crate::ownership::Access::Exclusive)
        )
    };
    let exclusive =
        |id: LocalId| body.locals[id].0.storage().is_some() || body.locals[id].0 == Ty::ByteArray;
    let mut new = Loans::new();
    // A list literal borrows both the temporary array in this frame
    // and each borrowed element source. Indexing keeps only the latter loans.
    if matches!(inst.op, Op::SliceLiteral(_) | Op::BorrowPlace(_)) {
        let owner = body
            .held
            .get(inst.dest)
            .map_or(Place::whole(inst.dest), |loan| loan.place);
        new.insert(
            (
                Place::whole(inst.dest),
                Origin {
                    owner,
                    site: inst.dest,
                },
            ),
            Loan {
                reserved: false,
                origin: body.sites[inst.site].clone(),
                when: flow.when.clone(),
                region: None,
                conflicts: BTreeMap::new(),
            },
        );
    }
    if let Op::Slice(owner, ..) | Op::ByteRef(owner, _) | Op::BufferView(owner) = inst.op
        && exclusive(owner)
    {
        new.insert(
            (
                Place::whole(inst.dest),
                Origin::new(body.storage(owner), inst.dest),
            ),
            Loan {
                reserved: false,
                origin: body.sites[inst.site].clone(),
                when: flow.when.clone(),
                region: match inst.op {
                    Op::Slice(_, start, end) => Some(Region::new(start, end)),
                    Op::ByteRef(_, index) => Some(Region::byte(index)),
                    _ => None,
                },
                conflicts: BTreeMap::new(),
            },
        );
    }
    // A whole &mut receiver lends its own slot through `from self`,
    // even when its fields only hold views of external storage.
    let mut lend = |owner: Place, view: Place| {
        new.insert(
            (
                view,
                Origin {
                    owner,
                    site: inst.dest,
                },
            ),
            Loan {
                reserved: false,
                origin: body.sites[inst.site].clone(),
                when: flow.when.clone(),
                region: None,
                conflicts: BTreeMap::new(),
            },
        );
    };
    match &inst.op {
        // The shared binding can cross a guard before its first .bytes() call.
        Op::CheckLive(alias) if let Some(&owner) = body.borrowed_buffers.get(*alias) => {
            lend(Place::whole(owner), Place::whole(*alias));
        }
        Op::Payload(src) | Op::UnwrapError(src, 0) if matches!(ty, Ty::SelfRef(..)) => {
            lend(Place::whole(*src), Place::whole(inst.dest))
        }
        Op::FieldView(src, i) => lend(Place::field(*src, *i), Place::whole(inst.dest)),
        Op::Copy(src) | Op::LendFields(src, _)
            if let Ty::SelfRef(record, _) | Ty::Fields(record, _) = ty =>
        {
            if matches!(ty, Ty::SelfRef(_, Some(_))) {
                lend(Place::whole(*src), Place::whole(inst.dest));
            }
            for (i, field) in aliases.records.get(record).fields.iter().enumerate() {
                if field.ty.holds_buffer() {
                    let source = if let Op::LendFields(_, indices) = &inst.op {
                        indices[i]
                    } else {
                        i
                    };
                    lend(Place::field(*src, source), Place::field(inst.dest, i));
                }
            }
        }
        _ => {}
    }
    if let Op::Call(_, args, _) = &inst.op {
        for source in from {
            let owner = args[source.param];
            if exclusive(owner) {
                new.insert(
                    (
                        Place::whole(inst.dest),
                        Origin::new(body.storage(owner), inst.dest),
                    ),
                    Loan {
                        reserved: ty == Ty::SlicePair,
                        origin: body.sites[inst.site].clone(),
                        when: flow.when.clone(),
                        region: None,
                        conflicts: BTreeMap::new(),
                    },
                );
            }
        }
    }
    for (&(place, origin), loan) in loans.iter_mut() {
        let owner = origin.owner.local;
        let view = place.local;
        if let Some(held) = body.held.get(origin.site) {
            // A selected reference carries its original field loan through
            // each copy at a join. Its slot can have several origins.
            let event = if (matches!(body.locals[view].0, Ty::SelectedField(..))
                || selected(body.locals[view].0))
                && view_inputs(body, &inst.op).any(|x| x == view)
            {
                Event::Use
            } else {
                body.held.event(body, aliases, inst, view, held)
            };
            match event {
                Event::Use => {
                    loan.use_at(
                        &body.sites[inst.site],
                        body,
                        proofs,
                        owner,
                        Some(held.place),
                        aliases,
                    )?;
                    if matches!(ty, Ty::SelectedField(..)) || selected(ty) {
                        merge_loan(&mut new, (Place::whole(inst.dest), origin), loan);
                    } else if let Op::BufferView(address) = inst.op {
                        // The field owns the bytes. Keep the address as the
                        // borrow site so a write through it also ends the view.
                        let source = Origin {
                            owner: held.place,
                            site: address,
                        };
                        merge_loan(&mut new, (Place::whole(inst.dest), source), loan);
                    }
                }
                Event::Conflict => {
                    loan.record(
                        &body.sites[inst.site],
                        Conflict {
                            when: loan.when.clone(),
                            overlap: None,
                        },
                    );
                }
                Event::None => {}
            }
            continue;
        }
        let writable = |ty| {
            matches!(
                ty,
                Ty::ByteArray | Ty::SlicePair | Ty::ByteRef(crate::ownership::Access::Exclusive)
            )
        };
        let mutable = loan.reserved || writable(body.locals[view].0);
        let reads = match &inst.op {
            Op::LendFields(_, indices) => place.field.is_none_or(|i| indices.contains(&i)),
            Op::FieldAddress(_, i) => place.field.is_none_or(|f| f == *i),
            Op::Field(src, i) | Op::FieldView(src, i) => {
                (ty.borrowed_view() || matches!(body.locals[*src].0, Ty::SelfRef(..)))
                    && place.field.is_none_or(|f| f == *i)
            }
            Op::Take(src) => body.locals[*src].0.borrowed_view(),
            _ => true,
        } && view_inputs(body, &inst.op).any(|x| x == view);
        let whole_receiver =
            origin.owner.field.is_none() && body.locals[owner].0.record().is_some();
        let writes = if whole_receiver || storage_field(body, aliases, origin.owner) {
            let shared = crate::ownership::Loan {
                place: origin.owner,
                access: crate::ownership::Access::Shared,
                span: loan.origin.clone(),
            };
            body.held.conflicts(body, aliases, inst, &shared)
                || matches!(inst.op, Op::Clear(p) | Op::Append { buffer: p, .. }
                    if p == Place::whole(origin.site))
        } else {
            match &inst.op {
                // Returning a slice lends it exclusively, just like
                // passing it to a call alongside a live reborrow.
                Op::Pair(args) if ty == Ty::SlicePair => args.contains(&owner),
                Op::Call(_, args, _) | Op::Rust(_, args) => {
                    exclusive(owner) && args.iter().any(|&arg| body.storage(arg) == owner)
                }
                Op::Slice(id, ..) | Op::ByteRef(id, _) => *id == owner && (mutable || writable(ty)),
                Op::GetByte(id, _)
                | Op::Index(id, _)
                | Op::Array(crate::moves::ArrayInit::Copy(id), _) => *id == owner && mutable,
                Op::Read(id) | Op::FileRead(.., id) => *id == owner,
                Op::Swap(places) => places
                    .iter()
                    .any(|p| p.field.is_none() && body.storage(p.local) == owner),
                Op::Take(id) if body.locals[*id].0.borrowed_view() => false,
                // Binding another immutable name reads the view. A handler
                // capture or exclusive match still reserves its owner.
                Op::CheckLive(id)
                    if body.locals[*id].0 == Ty::Bytes
                        || body.borrowed_buffers.get(*id).is_some() =>
                {
                    false
                }
                // Field writes only invalidate views of owned storage,
                // handled above. A sibling can hold an external input.
                Op::Append {
                    buffer:
                        Place {
                            local: id,
                            field: None,
                        },
                    ..
                }
                | Op::Take(id)
                | Op::MoveBuffer(id)
                | Op::Clear(Place {
                    local: id,
                    field: None,
                })
                | Op::Free { buffer: id, .. }
                | Op::Store(id, ..)
                | Op::CheckLive(id) => body.storage(*id) == owner,
                _ => false,
            }
        };
        if writes {
            let overlap = loan.region.clone().map(|view| {
                let write = match inst.op {
                    Op::ByteRef(_, i) => Write::Byte(i),
                    Op::Store(_, i, _) | Op::Index(_, i) | Op::GetByte(_, i) => {
                        Write::Byte(ByteIndex::At(i))
                    }
                    Op::Slice(_, a, b) => Write::Slice(Region::new(a, b)),
                    _ => Write::Whole,
                };
                (view, write)
            });
            loan.record(
                &body.sites[inst.site],
                Conflict {
                    when: loan.when.clone(),
                    overlap,
                },
            );
        }
        if reads {
            let record = matches!(body.locals[view].0, Ty::SelfRef(..)).then_some(origin.owner);
            loan.use_at(&body.sites[inst.site], body, proofs, owner, record, aliases)?;
            let inherited = match &inst.op {
                Op::FindText(source, _) => *source == view,
                Op::Call(_, args, _) => from.iter().any(|source| {
                    if args[source.param] != view {
                        return false;
                    }
                    // A stored lifetime selects the field's input, not the receiver slot.
                    if whole_receiver && origin.site == view {
                        return source.field.is_none();
                    }
                    source.field.is_none() || place.field.is_none() || source.field == place.field
                }),
                _ => {
                    ty.borrowed_view()
                        || matches!(
                            ty,
                            Ty::ByteArray | Ty::SlicePair | Ty::ByteRef(_) | Ty::SelectedField(..)
                        )
                }
            };
            let local_list = body.locals[owner].0.literal_element().is_some()
                && owner.into_raw().into_u32() as usize
                    >= proofs.signature.captures.len() + proofs.signature.params.len();
            if inherited && (!local_list || ty.literal_element().is_some()) {
                let mut next = loan.clone();
                next.reserved |= ty == Ty::SlicePair;
                next.region = match &inst.op {
                    Op::Slice(_, a, b) => loan.region.as_ref().map(|r| r.slice(*a, *b)),
                    Op::ByteRef(_, i) => loan.region.as_ref().map(|r| r.element(*i)),
                    Op::SliceText(..) | Op::FindText(..) | Op::Call(..) => {
                        next.region.map(Region::returned)
                    }
                    _ => next.region,
                };
                let mut origin = origin;
                if matches!(inst.op, Op::Slice(..) | Op::ByteRef(..)) && next.region != loan.region
                {
                    origin.site = inst.dest;
                }
                // A constructor can store the same view in several fields.
                // A call can rearrange fields, so its result keeps all
                // declared input loans until the last use of a view.
                if let Op::Record(fields) = &inst.op {
                    for (i, &id) in fields.iter().enumerate() {
                        if id == view {
                            merge_loan(&mut new, (Place::field(inst.dest, i), origin), &next);
                        }
                    }
                } else {
                    let field = match &inst.op {
                        Op::LendFields(_, indices) => place
                            .field
                            .and_then(|i| indices.iter().position(|&n| n == i)),
                        Op::Copy(_) | Op::Take(_) => place.field,
                        _ => None,
                    };
                    merge_loan(
                        &mut new,
                        (
                            Place {
                                local: inst.dest,
                                field,
                            },
                            origin,
                        ),
                        &next,
                    );
                }
            }
        }
    }
    loans.retain(|(view, _), _| view.local != inst.dest);
    loans.extend(new);
    Ok(())
}

pub fn check(
    body: &Body,
    proofs: &mut Proofs,
    functions: &[Signature],
    services: &[crate::effects::Service],
    aliases: &crate::aliases::Aliases,
) -> Result<()> {
    analyze::<true>(body, proofs, functions, services, aliases)
}

fn analyze<const PRUNE: bool>(
    body: &Body,
    proofs: &mut Proofs,
    functions: &[Signature],
    services: &[crate::effects::Service],
    aliases: &crate::aliases::Aliases,
) -> Result<()> {
    let live = PRUNE.then(|| live_views(body));
    let sig = proofs.signature;
    let params = body
        .locals
        .iter()
        .skip(sig.captures.len())
        .take(sig.params.len())
        .map(|(id, _)| id)
        .collect::<Vec<_>>();
    let mut initial = Flow::default();
    for &id in &params {
        if body.locals[id].0.borrowed_view() {
            let mut insert = |place| {
                initial.loans.insert(
                    (
                        place,
                        Origin {
                            owner: place,
                            site: id,
                        },
                    ),
                    Loan {
                        reserved: false,
                        origin: sig.span.clone(),
                        when: Conditions::default(),
                        region: None,
                        conflicts: BTreeMap::new(),
                    },
                );
            };
            if let Some(record) = body.locals[id].0.record() {
                for (i, field) in aliases.records.get(record).fields.iter().enumerate() {
                    if field.ty.borrowed_view() {
                        insert(Place::field(id, i));
                    }
                }
            } else {
                insert(Place::whole(id));
            }
        }
    }
    let mut incoming = BTreeMap::from([(body.entry, initial)]);
    let mut work = vec![body.entry];
    while let Some(id) = work.pop() {
        let mut flow = incoming[&id].clone();
        let block = &body.blocks[id];
        for inst in &block.instructions {
            let from: &[Source] = match &inst.op {
                Op::Call(target, ..) => target
                    .signature(functions, services)
                    .map_or(&[], |sig| sig.from.as_slice()),
                _ => &[],
            };
            transfer(&mut flow, inst, body, from, proofs, aliases)?;
        }
        if let Exit::Return(Some(value)) = block.exit {
            for (&(view, origin), loan) in &mut flow.loans {
                let owner = origin.owner;
                if view.local != value {
                    continue;
                }
                let source = body.array_owner(owner.local);
                // Moving a record into a function never lends its owned
                // storage to the caller, even if it also carries views.
                if (matches!(body.locals[owner.local].0, Ty::Record(_))
                    && storage_field(body, aliases, owner))
                    || !sig.from.iter().any(|s| {
                        params[s.param] == source && (s.field.is_none() || s.field == owner.field)
                    })
                {
                    let message = if let Some(i) = owner.field
                        && let Some(param) = params.iter().position(|&id| id == source)
                        && let Some(record) = sig.params[param].1.record()
                    {
                        let name = &sig.params[param].0;
                        let field = &aliases.records.get(record).fields[i].name;
                        format!(
                            "borrowed bytes could escape their owner, `{name}.{field}` is outside the declared return sources"
                        )
                    } else {
                        format!(
                            "borrowed {} could escape their owner",
                            borrowed_data(body, owner.local)
                        )
                    };
                    return Err(Error::new(body.sites[block.site].clone(), message)
                        .related(loan.origin.clone(), "borrow starts here"));
                }
                loan.use_at(
                    &body.sites[block.site],
                    body,
                    proofs,
                    owner.local,
                    None,
                    aliases,
                )?;
            }
        }
        for next in block.exit.successors() {
            let mut out = flow.clone();
            if let Exit::Propagate {
                result,
                dest,
                success,
                ..
            } = block.exit
            {
                if success == next {
                    out.forget(dest);
                    if body.locals[result].0.borrowed_view() {
                        out.loans.retain(|(view, _), _| view.local != dest);
                        for (&(view, owner), loan) in &flow.loans {
                            if view.local == result {
                                out.loans.insert((Place::whole(dest), owner), loan.clone());
                            }
                        }
                    }
                } else if body.locals[result].0.borrowed_view() {
                    // Only the success path carries the borrowed payload.
                    out.loans.retain(|(view, _), _| view.local != result);
                }
            }
            if let Exit::Branch { test, yes, no } = block.exit
                && next == no
                && yes != no
                && let Some(Instruction {
                    dest,
                    op: Op::IsSome(option),
                    ..
                }) = block.instructions.last()
                && *dest == test
            {
                out.loans.retain(|(view, _), _| view.local != *option);
            }
            if let Some(live) = &live {
                out.loans
                    .retain(|(view, _), _| live[next].contains(&view.local));
            }
            if let Some(guard) = choice(block, next)
                && !out.assume(guard)
            {
                continue;
            }
            if let Some(old) = incoming.get_mut(&next) {
                if !old.merge(&out) {
                    continue;
                }
            } else {
                incoming.insert(next, out);
            }
            work.push(next);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;
    use std::io;

    const SOURCE: &str = include_str!("../tests/programs/loan.alu");

    #[test]
    fn record_slice_copies_values_but_keeps_borrows_through_the_last_use() {
        let src = include_str!("../tests/programs/record-slice.alu");
        let p = compile(src).unwrap();
        assert_eq!(
            p.command(
                &[],
                &mut io::empty(),
                &mut vec![],
                &mut vec![],
                &mut crate::allocation::System
            ),
            Some(0)
        );
        for (invalid, reason) in [
            (
                src.replace(" implements Copy", ""),
                "slice elements must implement Copy",
            ),
            (
                src.replace("at >= parts.len()", "at > parts.len()"),
                "cannot prove",
            ),
            (
                src.replace("tail.tag = 11u8;", "buffer[0] = 0u8;"),
                "invalidate borrowed bytes",
            ),
            (
                src.replace(
                    "tail.tag = 11u8;",
                    "let held = first(parts); buffer[0] = 0u8; discard held.len();",
                ),
                "invalidate borrowed bytes",
            ),
            (src.replace("copy tail", "b\"other\""), "expected Part"),
            (
                format!(
                    "{src} fn leak(input: Bytes) -> &[Part] from input {{ &[Part {{ tag: 0u8, data: input }}] }}"
                ),
                "escape their owner",
            ),
        ] {
            let error = compile(&invalid).err().unwrap();
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }

    #[test]
    fn view_last_use_follows_both_arms_of_a_join() {
        let program = compile(SOURCE).unwrap();
        for (pattern, expected) in [(&b""[..], &b"xx\n"[..]), (b"abc", b"abc\n")] {
            let mut out = vec![];
            assert_eq!(
                program.stream(pattern, &mut io::empty(), &mut out),
                Some(Ok(true))
            );
            assert_eq!(out, expected);
        }
        for (conflict, owner) in [("buffer.clear();", "buffer"), ("array[0] = b'z';", "array")] {
            let bad = SOURCE.replace(
                "Stdout.line(alias)?;",
                &format!("{conflict} Stdout.line(alias)?;"),
            );
            let error = compile(&bad).err().unwrap();
            assert!(error.message.contains("borrowed bytes"), "{error:?}");
            let start = bad.find(&format!("let mut {owner}")).unwrap() + "let mut ".len();
            assert_eq!(error.labels()[1].1, "borrow starts here");
            assert_eq!(
                error.labels()[2],
                (start..start + owner.len(), "owner declared here".into())
            );
        }
        let source = include_str!("../tests/programs/early-clear.alu");
        let error = compile(source).err().unwrap().render("bad.alu", source);
        for span in ["b.clear()", "b.bytes()", "Stdout.line(alias)"] {
            assert!(error.contains(span), "{error}");
        }
    }

    #[test]
    fn view_last_use_cannot_escape_or_cross_an_exclusive_call() {
        for s in [
            "fn bad() -> Bytes { let a = [0u8; 1]; &a[0..1] }",
            "fn bad() -> Bytes { let a = [0u8; 1]; let v = &a[0..1]; id(v) } fn id(x: Bytes) -> Bytes { x }",
            "fn bad() -> Unit { let mut a = [0u8; 1]; let v = &a[0..1]; both(v, &mut a); } fn both(v: Bytes, a: &mut [u8]) -> Unit {}",
            "fn bad() -> Unit { let mut a = [0u8; 1]; let v = &a[0..1]; let mut i = 0; while i < 2 { discard v.len(); a[0] = 0u8; i += 1; } }",
        ] {
            let err = compile(s).err().unwrap();
            assert!(err.message.contains("borrowed bytes"), "{err:?}");
        }
    }
}

#[cfg(test)]
mod subslices {
    use crate::compiler::compile;

    #[test]
    fn loan_owner_follows_a_mutable_reborrow_to_its_parameter() {
        let source = "fn update(data: &mut [u8]) -> Unit {
            let part = &mut data[0..data.len()];
            let saved = &part[0..part.len()];
            part[0] = 0u8;
            discard saved.len();
        }";
        let error = compile(source).err().unwrap();
        assert_eq!(&source[error.span.clone()], "part[0]");
        assert_eq!(&source[error.labels()[1].0.clone()], "&part[0..part.len()]");
        let start = source.find("data:").unwrap();
        assert_eq!(
            error.labels()[2],
            (start..start + "data".len(), "owner declared here".into())
        );
    }

    #[test]
    fn original_owner_stays_borrowed_through_slices_and_calls() {
        let source = include_str!("../tests/programs/subslice.alu");
        compile(source).unwrap();
        let stale = include_str!("../tests/programs/stale-subslice.alu");
        for (src, reason) in [
            (stale.to_string(), "invalidate borrowed bytes"),
            (
                source.replace(
                    "discard Stdout.line(last)",
                    "data[1] = b'z'; discard Stdout.line(last)",
                ),
                "invalidate borrowed bytes",
            ),
            (
                include_str!("../tests/programs/escaping-arm.alu").to_string(),
                "outlive the array",
            ),
            (
                source.replace("if alias.len() == 0 { return alias; }", ""),
                "slice range",
            ),
            (
                source.replace("&alias[1..alias.len()]", "&alias[alias.len()..0]"),
                "slice range",
            ),
        ] {
            let err = compile(&src).err().unwrap();
            assert!(err.message.contains(reason), "{err:?}");
        }
        compile("fn end(x: Bytes) -> Bytes { &x[x.len()..x.len()] }").unwrap();
    }
}

#[cfg(test)]
mod field_storage {
    use crate::compiler::compile;

    #[test]
    fn derived_views_prevent_splitting_or_exclusively_borrowing_the_owner() {
        let src = include_str!("../tests/programs/field-storage.alu");
        for (src, reason) in [
            (
                src.replace("    discard Stdout.line(part);", "").replace(
                    "Buffer.free(move data, alloc);",
                    "Buffer.free(move data, alloc); discard Stdout.line(part);",
                ),
                "invalidate borrowed bytes",
            ),
            (
                src.replace("    discard Stdout.line(bytes(name));", "")
                    .replace(
                        "String.free(move label, alloc);",
                        "String.free(move label, alloc); discard Stdout.line(bytes(name));",
                    ),
                "invalidate borrowed bytes",
            ),
            (
                src.replace("state.update();", "state.update(); let whole = &mut state;"),
                "invalidate borrowed bytes",
            ),
            (
                src.replace(
                    "state.update();",
                    "state.update(); let dataRef = &mut state.data;",
                ),
                "invalidate borrowed bytes",
            ),
            (
                src.replace(
                    "state.update();",
                    "state.update(); let labelRef = &mut state.label;",
                ),
                "invalidate borrowed bytes",
            ),
            (
                src.replace("saved.*.bytes().len()", "saved.*.asStr().len()"),
                "invalid Buffer method",
            ),
            (
                src.replace("saved.*.bytes().len()", "saved.*.len()")
                    .replace("let { label, .._ }", "discard saved.*; let { label, .._ }"),
                "cannot copy an owned field",
            ),
            (
                src.replace("if same", "discard state.data.len(); if same"),
                "moved struct",
            ),
        ] {
            let err = compile(&src).err().unwrap();
            assert!(err.message.contains(reason), "{err:?} expected {reason}");
        }
    }

    #[test]
    fn whole_and_partial_receivers_protect_their_declared_storage() {
        let template = "
            struct State<A> { data: Buffer<A>, label: String<A>, count: usize }
            impl State {
                fn line(RECEIVER) -> Bytes from SOURCE { self.data.bytes() }
                fn update(self only { &mut count }) -> Unit { self.count = 1; }
                fn exclusive(self only { &mut data }) -> Unit {}
            }
            fn via(x: State only { &data }) -> Bytes from x.data { x.data.bytes() }
            fn test<A>(mut state: State<A>, alloc: &mut Allocator<A>) -> Unit needs Free<A> {
                let hold = &state.data;
                let line = VIEW;
                BEFORE
                discard line.len();
                AFTER
                let { data, label, .._ } = move state;
                Buffer.free(move data, alloc);
                String.free(move label, alloc);
            }";
        for recv in [
            "&self",
            "self only { &data }",
            "self only { &count, &data }",
        ] {
            let code = template
                .replace("RECEIVER", recv)
                .replace("SOURCE", if recv == "&self" { "self" } else { "self.data" });
            for view in [
                "state.line()",
                "state.data.bytes()",
                "via(&state)",
                "hold.*.bytes()",
            ] {
                let whole = view == "state.line()" && recv == "&self";
                for (access, conflict) in [
                    ("let borrowed = &mut state.data;", true),
                    ("let borrowed = &mut state.label;", whole),
                    ("let borrowed = &mut state;", true),
                    ("state.update();", false),
                    ("state.exclusive();", true),
                ] {
                    for before in [true, false] {
                        let src = code
                            .replace("VIEW", view)
                            .replace("BEFORE", if before { access } else { "" })
                            .replace("AFTER", if before { "" } else { access });
                        let checked = compile(&src);
                        if before && conflict {
                            let err = checked.err().expect(&src);
                            assert!(
                                err.message.contains("invalidate borrowed bytes"),
                                "{src} {err:?}"
                            );
                        } else {
                            checked.unwrap();
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn selected_storage_checks_call_arguments_in_either_order() {
        let template = include_str!("../tests/programs/selected-storage.alu");
        for scope in ["&mut Pair<A>", "Pair<A> only { &mut left }"] {
            for view in ["p.*.bytes()", "part"] {
                for reverse in [false, true] {
                    let owner = format!("pair: {scope}");
                    let mut params = [owner.as_str(), "line: Bytes"];
                    let mut args = ["&mut row", view];
                    if reverse {
                        params.reverse();
                        args.reverse();
                    }
                    let display = format!(
                        "fn display<A>({}) -> Unit needs Stdout {{ pair.left.clear(); discard Stdout.line(line); }}",
                        params.join(", ")
                    );
                    let call = format!("display({});", args.join(", "));
                    let source = |stmt: &str| {
                        format!(
                            "{display}\n{}",
                            template.replace("discard Stdout.line(part);", stmt)
                        )
                    };
                    let err = compile(&source(&call)).err().unwrap();
                    assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
                    let guarded = source(&format!("if !first {{ {call} }}"));
                    let result = compile(&guarded);
                    if scope.starts_with("&mut") {
                        assert!(
                            result
                                .err()
                                .unwrap()
                                .message
                                .contains("invalidate borrowed bytes")
                        );
                    } else {
                        result.unwrap();
                    }
                }
            }
        }
    }

    #[test]
    fn a_moved_record_can_return_independent_views_only() {
        let src = include_str!("../tests/programs/owned-views.alu");
        compile(src).unwrap();
        let bad = src
            .replace(
                "let { data, line }",
                "let own = state.data.bytes(); let { data, line }",
            )
            .replace("    line\n", "    own\n");
        let err = compile(&bad).err().unwrap();
        assert!(
            err.message.contains("escape") || err.message.contains("invalidate borrowed bytes"),
            "{err:?}"
        );
    }
}

#[cfg(test)]
#[path = "../tests/support/field_loans.rs"]
mod field_loans;

#[test]
fn ownership_model_checks_selected_fields_through_the_last_read() {
    use crate::{allocation::System, compiler::compile};
    let mut rejected = 0;
    let suite = field_loans::suite(|source| {
        rejected += 1;
        let err = compile(source)
            .err()
            .unwrap_or_else(|| panic!("accepted {source}"));
        assert!(
            err.message.contains("invalidate borrowed bytes"),
            "{source}\n{err:?}"
        );
        let origin = err
            .labels()
            .iter()
            .find(|(_, label)| label == "borrow starts here")
            .unwrap();
        let borrow = &source[origin.0.clone()];
        let conflict = &source[err.span.clone()];
        assert!(
            origin.0.start < source.find("let line").unwrap()
                && err.span.start > source.find("let q").unwrap()
                && conflict.starts_with("&mut row.")
                && borrow.contains("row.")
                && borrow.split('.').next_back() == conflict.split('.').next_back(),
            "{source}\n{err:?}"
        );
        assert!(
            err.labels()
                .iter()
                .any(|(span, _)| &source[span.clone()] == "Stdout.line(part)"),
            "{source}\n{err:?}"
        );
    });
    let program = compile(&suite.program)
        .unwrap_or_else(|e| panic!("{}", e.render("choices.alu", &suite.program)));
    for n in 0..suite.output.len() {
        let mut out = vec![];
        let status = program.command(
            &[b"x".as_slice(); 4][..=n],
            &mut std::io::empty(),
            &mut out,
            &mut vec![],
            &mut System,
        );
        assert_eq!(status, Some(0));
        suite.check_output(n, &out);
    }
    println!(
        "{rejected} rejected, {} valid field choices",
        suite.output[0].lines().count() / 3
    );
}

#[test]
fn ownership_model_renews_a_method_result_on_each_loop_iteration() {
    use crate::{allocation::System, compiler::compile};
    for (source, outputs) in field_loans::result_loops() {
        let program = compile(&source).unwrap_or_else(|e| panic!("{source}\n{e:?}"));
        for (n, expected) in outputs.iter().enumerate() {
            let mut out = vec![];
            let status = program.command(
                &[b"x".as_slice(); 3][..=n],
                &mut std::io::empty(),
                &mut out,
                &mut vec![],
                &mut System,
            );
            assert_eq!(status, Some(0), "{source}");
            assert_eq!(out, expected.as_bytes(), "{source}");
        }

        let stale = source
            .replace("discard Stdout.line(part);", "")
            .replace("i +=", "discard Stdout.line(part); i +=");
        let err = compile(&stale)
            .err()
            .unwrap_or_else(|| panic!("accepted {stale}"));
        assert!(err.message.contains("invalidate borrowed bytes"), "{err:?}");
        assert_eq!(&stale[err.span.clone()], "move result");
        for (label, site) in [
            ("borrow starts here", "Ok(r)"),
            ("this use still needs the bytes", "Stdout.line(part)"),
        ] {
            let start = stale.find(site).unwrap();
            assert!(
                err.labels()
                    .iter()
                    .any(|(span, text)| text == label && *span == (start..start + site.len())),
                "{stale}\n{err:?}"
            );
        }
    }
}
