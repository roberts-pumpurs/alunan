use super::*;
use crate::adr_0042_reusable_indices::Limit;
use crate::effects::{Effect, Provider};

// Specialize by installation site. The values of its captures travel
// with each call. None denotes an unbound provider of the export root.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Instance {
    pub function: usize,
    pub providers: Vec<Option<(usize, usize)>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Boundary {
    Function(usize),
    Operation(usize, usize),
    Rust(usize),
}

pub(super) struct Selection<'a> {
    pub queue: Vec<Instance>,
    names: &'a [String],
    substitutions: Vec<Option<(Boundary, String)>>,
    operations: std::collections::BTreeMap<String, (usize, usize)>,
}

impl<'a> Selection<'a> {
    pub fn new(index: usize, sig: &Signature, names: &'a [String]) -> Self {
        Self {
            queue: vec![Instance {
                function: index,
                providers: vec![None; sig.callback_offset()],
            }],
            substitutions: vec![None; names.len()],
            operations: Default::default(),
            names,
        }
    }

    fn register(&mut self, instance: Instance) -> usize {
        if let Some(i) = self.queue.iter().position(|other| other == &instance) {
            return i;
        }
        let index = self.queue.len();
        self.queue.push(instance);
        index
    }

    pub fn assumptions(self) -> std::result::Result<String, String> {
        self.substitutions
            .into_iter()
            .zip(self.names)
            .map(|(entry, name)| {
                entry
                    .map(|(_, data)| data)
                    .ok_or_else(|| format!("unused or repeated Lean assumption {name}"))
            })
            .collect::<std::result::Result<Vec<_>, _>>()
            .map(|v| v.join(", "))
    }
}

pub(super) fn check_contract(sig: &Signature, installed: bool) -> Result<&'static str> {
    if sig.needs.iter().any(|e| {
        !matches!(
            e,
            Effect::User(_)
                | Effect::Stdin
                | Effect::Stdout
                | Effect::Stall
                | Effect::Suspend
                | Effect::Alloc(_)
                | Effect::Free(_)
        )
    }) || (!installed && !sig.captures.is_empty())
        || !sig.callbacks.is_empty()
        || !sig.predicates.is_empty()
        || sig.result_predicate.is_some()
        || !sig.limits.is_empty()
        || sig.slices.is_some()
    {
        return Err(Error::new(
            sig.span.clone(),
            "Lean export does not support these effects, unbound captures, callbacks or refinements",
        ));
    }
    let Some((bound, site)) = &sig.result_bound else {
        return Ok("");
    };
    if installed && matches!(bound.single(), Some((Binary::Le, Limit::Slot(0)))) {
        match (sig.params.as_slice(), sig.result) {
            ([(_, Ty::ByteArray)], Ty::READ) => return Ok(" .readCount"),
            ([(_, Ty::Bytes)], Ty::Result(ResultShape::USIZE, Errors::WRITE)) => {
                return Ok(" .writeCount");
            }
            _ => {}
        }
    }
    Err(Error::new(
        site.declaration.clone(),
        "Lean export only supports the result bound n <= data.len() on installed read or write handlers",
    ))
}

pub(super) fn host_stdout(program: &Program, service: usize) -> bool {
    let interface = &program.interfaces[service];
    interface.name.strip_prefix(crate::host::PREFIX) == Some("Stdout")
        && program
            .aliases
            .visibility
            .toolchain(&interface.operations[0].span)
}

impl Graph<'_, '_> {
    fn provider(&self, provider: Provider) -> Option<(usize, usize)> {
        match provider {
            Provider::Local(index) => Some((self.instance.function, index)),
            Provider::Parameter(i) => self.instance.providers[i],
        }
    }

    fn pass_captures(
        &mut self,
        provider: Provider,
        args: &mut Vec<usize>,
        span: &Span,
    ) -> Result<()> {
        match provider {
            Provider::Local(index) => {
                for &id in &self.body.installations[index].captures {
                    args.push(self.local(id, span)?);
                }
            }
            Provider::Parameter(i) => args.extend(self.provider_slots[i].clone()),
        }
        Ok(())
    }

    fn assume(
        &mut self,
        id: usize,
        boundary: Boundary,
        sig: &Signature,
        span: &Span,
    ) -> Result<String> {
        let name = &self.selection.names[id];
        if let Some((previous, _)) = &self.selection.substitutions[id] {
            if *previous != boundary {
                return Err(Error::new(
                    span.clone(),
                    format!("ambiguous Lean assumption {name}"),
                ));
            }
        } else {
            let params = self.parameters(sig)?;
            check_contract(sig, false)?;
            if !sig.needs.is_empty() {
                return Err(Error::new(
                    span.clone(),
                    "cannot assume an effectful callee",
                ));
            }
            let kind = match boundary {
                Boundary::Function(_) | Boundary::Rust(_) => "function",
                Boundary::Operation(..) => "operation",
            };
            let result = self.checked_type(sig.result, &sig.span)?;
            let data = format!("⟨.{kind} {:?}, [{params}], {result}⟩", name.as_bytes());
            self.selection.substitutions[id] = Some((boundary, data));
        }
        Ok(format!("(.assumed {id})"))
    }

    pub(super) fn rust_target(&mut self, index: usize, span: &Span) -> Result<String> {
        use crate::adr_0092_binding_generation::{ByteInput, Mode, Output, Payload, Signature};
        use crate::ownership::Access;
        let rust = &self.program.aliases.visibility.rust;
        let call = &rust.calls[index];
        let Some(native) = call.native.as_ref().filter(|native| {
            call.mode == Mode::Reviewed
                && matches!(
                    native.signature,
                    Signature {
                        bytes: Some(ByteInput::Slice(Access::Shared)),
                        owner: None,
                        visitor: None,
                        output: Output::Value(Payload::U32),
                    }
                )
        }) else {
            return Err(Error::new(
                span.clone(),
                "Lean export requires a reviewed fn(Bytes) -> u32 Rust import",
            ));
        };
        let alias = &rust.dependencies[call.dependency].alias;
        let name = format!("rust::{alias}::{}", call.path.join("::"));
        let Some(id) = self.selection.names.iter().position(|n| n == &name) else {
            return Err(Error::new(
                span.clone(),
                format!("Rust call requires --assume {name}"),
            ));
        };
        // Bind the assumed event to the compiled entry, including target,
        // dependency fingerprint and specialization. The alias alone can drift.
        let boundary = Boundary::Rust(index);
        let entry = &mut self.selection.substitutions[id];
        if entry
            .as_ref()
            .is_some_and(|(previous, _)| *previous != boundary)
        {
            return Err(Error::new(
                span.clone(),
                format!("ambiguous Lean assumption {name}"),
            ));
        }
        let symbol = native.symbol.as_bytes();
        *entry = Some((boundary, format!("⟨.function {symbol:?}, [.bytes], .u32⟩")));
        Ok(format!("(.assumed {id})"))
    }

    pub(super) fn target(
        &mut self,
        target: &Target,
        captures: &mut Vec<usize>,
        span: &Span,
    ) -> Result<String> {
        let program = self.program;
        match target {
            Target::Abstract(_) | Target::Tail(_) => Err(Error::new(
                span.clone(),
                "Lean export does not support abstract or tail calls",
            )),
            Target::Function(call) => {
                let sig = &program.signatures[call.function];
                let name = declaration_name(&sig.name);
                if let Some(id) = self.selection.names.iter().position(|n| n == name) {
                    return self.assume(id, Boundary::Function(call.function), sig, span);
                }
                check_contract(sig, false)?;
                for &provider in &call.providers {
                    self.pass_captures(provider, captures, span)?;
                }
                let providers = call.providers.iter().map(|p| self.provider(*p)).collect();
                let id = self.selection.register(Instance {
                    function: call.function,
                    providers,
                });
                Ok(format!("(.body {id})"))
            }
            Target::Operation {
                service,
                provider,
                slot,
            } => {
                let interface = &program.interfaces[*service];
                let op = &interface.operations[*slot];
                let name = format!("{}.{}", declaration_name(&interface.name), op.name);
                let operation = (*service, *slot);
                if self
                    .selection
                    .operations
                    .insert(name.clone(), operation)
                    .is_some_and(|previous| previous != operation)
                {
                    return Err(Error::new(
                        span.clone(),
                        format!("ambiguous Lean operation {name}"),
                    ));
                }
                let Some((owner, index)) = self.provider(*provider) else {
                    let Some(id) = self.selection.names.iter().position(|n| n == &name) else {
                        return Err(Error::new(
                            span.clone(),
                            format!(
                                "unbound Lean operation {name}, export an installed root or supply --assume {name}"
                            ),
                        ));
                    };
                    return self.assume(id, Boundary::Operation(*service, *slot), op, span);
                };
                let installation = &program.bodies[owner].installations[index];
                let method = &installation.methods[*slot];
                let sig = &program.signatures[method.function];
                // Only the bounded byte writer can forward to native stdout.
                let stdout_write = sig.result_bound.is_some()
                    && sig.result == Ty::Result(ResultShape::USIZE, Errors::WRITE)
                    && matches!(sig.needs.as_slice(),
                        [Effect::User(i)] | [Effect::User(i), Effect::Suspend]
                        | [Effect::Suspend, Effect::User(i)] if host_stdout(program, *i));
                if !method.providers.is_empty() && !stdout_write {
                    return Err(Error::new(
                        span.clone(),
                        "Lean export requires a handler without nested providers",
                    ));
                }
                // Resolution checked the method and operation against the same bound.
                let bound = check_contract(sig, true)?;
                self.pass_captures(*provider, captures, span)?;
                let id = self.selection.register(Instance {
                    function: method.function,
                    providers: vec![None; method.providers.len()],
                });
                Ok(format!("(.handler {:?} {id}{bound})", name.as_bytes()))
            }
        }
    }
}
