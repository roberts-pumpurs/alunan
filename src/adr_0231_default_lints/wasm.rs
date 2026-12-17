use super::{Fact, Finding, LineOutput, Span, Ty};
use std::collections::BTreeMap;
use wasmi::{
    CompilationMode, Config, Engine, ExternType, Instance, Module, OperatorCost, Store, ValType,
};
use wasmparser::{Operator, Parser, Payload};
use wast::{
    Wat,
    core::ModuleKind,
    lexer::{Lexer, TokenKind},
    parser::{ParseBuffer, parse},
};

pub(super) struct Rule<'a> {
    pub version: &'a str,
    message: &'a str,
    module: Module,
}

fn encode(source: &str) -> Result<Vec<u8>, String> {
    let mut depth = 0usize;
    for token in Lexer::new(source).iter(0) {
        match token.map_err(|e| e.to_string())?.kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => depth = depth.saturating_sub(1),
            _ => continue,
        }
        if depth > 64 {
            return Err("WAT nesting exceeds 64".into());
        }
    }
    let buffer = ParseBuffer::new(source).map_err(|e| e.to_string())?;
    let Wat::Module(mut module) = parse::<Wat>(&buffer).map_err(|e| e.to_string())? else {
        return Err("expected a core WebAssembly module".into());
    };
    if !matches!(module.kind, ModuleKind::Text(_)) {
        return Err("binary modules are forbidden".into());
    }
    module.encode().map_err(|e| e.to_string())
}

fn restrict(bytes: &[u8]) -> Result<(), String> {
    for payload in Parser::new(0).parse_all(bytes) {
        match payload.map_err(|e| e.to_string())? {
            Payload::ImportSection(_) => return Err("imports are forbidden".into()),
            Payload::StartSection { .. } => return Err("start functions are forbidden".into()),
            Payload::TableSection(_) | Payload::ElementSection(_) => {
                return Err("tables are forbidden".into());
            }
            Payload::DataSection(_) | Payload::DataCountSection { .. } => {
                return Err("data segments are forbidden".into());
            }
            Payload::CodeSectionEntry(body) => {
                let mut depth = 0usize;
                for op in body.get_operators_reader().map_err(|e| e.to_string())? {
                    match op.map_err(|e| e.to_string())? {
                        Operator::MemoryGrow { .. } => {
                            return Err("memory.grow is forbidden".into());
                        }
                        Operator::Loop { .. } | Operator::Block { .. } | Operator::If { .. } => {
                            depth += 1
                        }
                        Operator::End => depth = depth.saturating_sub(1),
                        _ => continue,
                    }
                    if depth > 64 {
                        return Err("control nesting exceeds 64".into());
                    }
                }
            }
            _ => (),
        }
    }
    Ok(())
}

impl<'a> Rule<'a> {
    pub fn compile(source: &str, version: &'a str, message: &'a str) -> Result<Self, String> {
        let bytes = encode(source)?;
        restrict(&bytes)?;
        let mut config = Config::default();
        config
            .wasm_mutable_global(false)
            .wasm_sign_extension(false)
            .wasm_saturating_float_to_int(false)
            .wasm_multi_value(false)
            .wasm_multi_memory(false)
            .wasm_bulk_memory(false)
            .wasm_reference_types(false)
            .wasm_tail_call(false)
            .wasm_extended_const(false)
            .floats(false)
            .set_max_recursion_depth(64)
            .set_max_stack_height(1024 * 1024)
            .compilation_mode(CompilationMode::Eager)
            .consume_fuel(true)
            .operator_cost(OperatorCost {
                nop: 1,
                drop: 1,
                block: 1,
                loop_: 1,
                unreachable: 1,
                return_: 1,
                else_: 1,
                end: 1,
                ..OperatorCost::default()
            });
        let module = Module::new(&Engine::new(&config), bytes).map_err(|e| e.to_string())?;
        if module.exports().count() != 2
            || !matches!(module.get_export("memory"), Some(ExternType::Memory(m)) if m.minimum() == 1 && m.maximum() == Some(1))
            || !matches!(module.get_export("lint_v1"), Some(ExternType::Func(f)) if f.params() == [ValType::I32] && f.results().is_empty())
        {
            return Err("expected only fixed memory (1 1) and lint_v1(i32) -> () exports".into());
        }
        Ok(Self {
            version,
            message,
            module,
        })
    }

    fn execute(&self, records: &[[u8; 4]]) -> Result<Vec<usize>, String> {
        if records.len() > 16_384 {
            return Err("more than 16384 discard records in one function".into());
        }
        let mut store = Store::new(self.module.engine(), ());
        store
            .set_fuel(1024 + 128 * records.len() as u64)
            .map_err(|e| e.to_string())?;
        let instance = Instance::new(&mut store, &self.module, &[]).map_err(|e| e.to_string())?;
        let memory = instance.get_memory(&store, "memory").unwrap();
        let entry = instance
            .get_typed_func::<i32, ()>(&store, "lint_v1")
            .map_err(|e| e.to_string())?;
        memory
            .write(&mut store, 0, records.as_flattened())
            .map_err(|e| e.to_string())?;
        entry
            .call(&mut store, records.len() as i32)
            .map_err(|e| format!("trap: {e}"))?;
        let mut marks = Vec::new();
        for (i, (input, output)) in records
            .iter()
            .zip(memory.data(&store).as_chunks::<4>().0)
            .enumerate()
        {
            if input[..3] != output[..3] {
                return Err(format!("changed input bytes at record {i}"));
            }
            match output[3] {
                0 => (),
                1 => marks.push(i),
                mark => return Err(format!("invalid mark {mark} at record {i}")),
            }
        }
        Ok(marks)
    }
}

pub(super) fn findings<'a>(
    rules: &BTreeMap<&'a str, Rule<'_>>,
    facts: &[Fact],
) -> Result<Vec<Finding<'a>>, String> {
    let mut findings = Vec::new();
    if rules.is_empty() {
        return Ok(findings);
    }
    let mut functions: BTreeMap<usize, Vec<(&Span, [u8; 4])>> = BTreeMap::new();
    for fact in facts {
        if let Fact::Discard {
            function,
            statement,
            ty,
            line,
            propagated,
            ..
        } = fact
        {
            let ty = match ty {
                Ty::Unit => 1,
                Ty::Result(..) => 2,
                _ => 0,
            };
            let operation = match line {
                Some(LineOutput::Stderr) => 1,
                Some(LineOutput::Stdout) => 2,
                None => 0,
            };
            functions
                .entry(*function)
                .or_default()
                .push((statement, [ty, operation, u8::from(*propagated), 0]));
        }
    }
    for mut sites in functions.into_values() {
        sites.sort_unstable_by_key(|(span, _)| span.start);
        let records = sites.iter().map(|(_, record)| *record).collect::<Vec<_>>();
        for (&id, rule) in rules {
            let marks = rule
                .execute(&records)
                .map_err(|e| format!("{id} execute lints/{id}.wat: {e}"))?;
            for i in marks {
                let statement = sites[i].0;
                findings.push(Finding {
                    id,
                    statement: statement.start,
                    primary: statement.clone(),
                    related: None,
                    message: rule.message.into(),
                    call: None,
                });
            }
        }
    }
    Ok(findings)
}
