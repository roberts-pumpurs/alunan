//! Evaluate explicit calls after checking the whole graph. Both execution
//! paths receive the same constant. A hit never skips checking a body.
use crate::{
    adr_0038_cache_lifetime::Cache,
    compiler::Program,
    data::{Op, Signature, Span, Ty},
    diagnostic::{Error, Result},
};
use std::sync::Arc;

pub const BUDGET: usize = 4096;

#[derive(PartialEq, Eq, Hash)]
pub enum Input {
    Scalar(usize),
    Bytes(Arc<[u8]>),
}

pub fn check_signature(sig: &Signature, count: usize, span: &Span) -> Result<()> {
    let scalar = |ty| {
        matches!(
            ty,
            Ty::Bool | Ty::U8 | Ty::U32 | Ty::U64 | Ty::I64 | Ty::Usize | Ty::Int
        )
    };
    if !scalar(sig.result)
        || !sig.captures.is_empty()
        || !sig.callbacks.is_empty()
        || !sig.limits.is_empty()
        || !sig.predicates.is_empty()
        || sig
            .params
            .iter()
            .any(|&(_, ty)| !scalar(ty) && !matches!(ty, Ty::Bytes | Ty::Text))
    {
        return Err(Error::new(
            span.clone(),
            "comptime requires plain literal parameters and a Boolean or integer result",
        )
        .related(sig.span.clone(), "function declared here"));
    }
    if count != sig.params.len() {
        return Err(Error::new(
            span.clone(),
            format!(
                "{} expects {} arguments, got {count}",
                sig.name,
                sig.params.len()
            ),
        ));
    }
    Ok(())
}

impl Program {
    pub(crate) fn fold_comptime(
        &mut self,
        call_order: Vec<usize>,
        cache: Option<&Cache>,
        trace: bool,
    ) -> Result<()> {
        let requested = self.bodies.iter().any(|body| {
            body.blocks
                .values()
                .flat_map(|b| &b.instructions)
                .any(|i| matches!(i.op, Op::Comptime(..)))
        });
        if !requested && !trace {
            return Ok(());
        }
        let addresses = self.definition_addresses();
        if trace {
            addresses.trace(self);
        }
        if !requested {
            return Ok(());
        }

        // Calls inside a helper must already be folded before interpreting
        // the helper. Termination checking rejects cycles through comptime.
        for caller in call_order {
            let body = &self.bodies[caller];
            let mut answers = Vec::new();
            for (id, block) in body.blocks.iter() {
                for (pos, inst) in block.instructions.iter().enumerate() {
                    let Op::Comptime(function, inputs) = &inst.op else {
                        continue;
                    };
                    let sig = &self.signatures[*function];
                    let error = |reason| {
                        Error::new(body.sites[inst.site].clone(), reason)
                            .related(sig.span.clone(), format!("evaluating `{}`", sig.name))
                    };
                    let address = addresses.values[*function]
                        .ok_or_else(|| error("comptime requires a supported definition address"))?;
                    let entry = cache.map(|c| c.comptime(address, inputs));
                    let value = if let Some(value) = entry.as_ref().and_then(|e| e.scalar()) {
                        if trace {
                            eprintln!("reuse comptime({})", sig.name);
                        }
                        value
                    } else {
                        if trace {
                            eprintln!("evaluate comptime({})", sig.name);
                        }
                        let value = self.evaluate_comptime(*function, inputs).map_err(error)?;
                        if let Some(entry) = entry
                            && let Err(e) = entry.publish_scalar(value)
                            && trace
                        {
                            eprintln!("could not save comptime({}): {e}", sig.name);
                        }
                        value
                    };
                    answers.push((id, pos, value));
                }
            }
            for (id, pos, value) in answers {
                self.bodies[caller].blocks[id].instructions[pos].op = Op::Constant(value);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{compiler::compile, data::Op};

    #[test]
    fn comptime_embeds_the_scalar_and_drops_arguments_from_the_caller() {
        let p = compile(
            r#"
           fn answer() -> usize { comptime count(b"abc", true) }
           fn count(bytes: Bytes, include: Bool) -> usize {
               if include { bytes.len() } else { 0 }
           }
        "#,
        )
        .unwrap();
        let body = &p.bodies[0];
        let code = &body.blocks[body.entry].instructions;
        assert_eq!(code.len(), 1);
        assert!(matches!(code[0].op, Op::Constant(3)));
    }

    #[test]
    fn comptime_cannot_bypass_input_contracts_or_call_itself() {
        for (src, reason) in [
            (
                "fn f(n: { x: usize | x < 4 }) -> Bool { true } fn g() -> Bool { comptime f(5) }",
                "plain literal",
            ),
            (
                "fn f(n: usize) -> Bool { comptime f(1) }",
                "recursive calls",
            ),
            (
                "fn f(n: usize) -> Bool { comptime g(0) } fn g(n: usize) -> Bool { f(0) }",
                "cyclic comptime",
            ),
        ] {
            let error = compile(src).err().unwrap();
            assert!(error.message.contains(reason), "{error:?}");
        }
    }
}
