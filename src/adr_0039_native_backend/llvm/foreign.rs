use super::*;
use crate::adr_0092_binding_generation::{
    ByteInput, Operation, Output, Payload, RUST_ERROR, Visitor,
};

impl Function<'_> {
    pub(super) fn foreign(&mut self, inst: &Instruction) -> Result<(), String> {
        let Op::Rust(operation, args) = &inst.op else {
            unreachable!()
        };
        let program = self.program;
        let rust = &program.aliases.visibility.rust;
        let dst = inst.dest;
        let (index, slot) = match *operation {
            Operation::Release(id) => {
                let owner = self.rust_pointer(args[0]);
                let symbol = &rust.owners[id.0].release;
                self.declare(format!("declare void @{symbol}(ptr)"));
                self.emit(format!("call void @{symbol}(ptr {owner})"));
                self.store(dst, 0, "0");
                return Ok(());
            }
            Operation::Invoke(index) => (index, None),
            Operation::Visit { index, slot } => (index, Some(slot)),
        };
        let native = rust.calls[index]
            .native
            .as_ref()
            .ok_or("missing checked Rust binding")?;
        let signature = native.signature;
        let mut locals = args.iter().copied();
        let mut params = Vec::new();
        if signature.owner.is_some() {
            params.push(("ptr", self.rust_pointer(locals.next().unwrap())));
        }
        if let Some(input) = signature.bytes {
            let bytes = locals.next().unwrap();
            params.push(("ptr", self.rust_pointer(bytes)));
            if matches!(input, ByteInput::Slice(_)) {
                params.push(("i64", self.load(bytes, 1)));
            }
        }
        if let Some(slot) = slot {
            let callback = self.rust_visitor(signature.visitor.unwrap());
            params.push(("ptr", format!("%s{slot}")));
            params.push(("ptr", callback.into()));
        }
        if signature.output.array_len().is_some() {
            params.push(("ptr", self.rust_pointer(locals.next().unwrap())));
        }

        let symbol = &native.symbol;
        match signature.output {
            Output::Value(payload) => {
                let value = match payload {
                    Payload::U32 => {
                        let call = self.rust_call(symbol, "i32", &params);
                        let value = self.value(call);
                        self.value(format!("zext i32 {value} to i64"))
                    }
                    Payload::Owner(_) => {
                        let call = self.rust_call(symbol, "ptr", &params);
                        let owner = self.value(call);
                        self.value(format!("ptrtoint ptr {owner} to i64"))
                    }
                    Payload::Array(_) => {
                        let call = self.rust_call(symbol, "void", &params);
                        self.emit(call);
                        "0".into()
                    }
                };
                self.store(dst, 0, &value);
            }
            Output::OptionU8 => {
                self.store(dst, 0, "0");
                params.push(("ptr", self.ptr(dst)));
                let some = self.rust_status(symbol, &params);
                let byte = self.load(dst, 0);
                let value = self.value(format!(
                    "select i1 {some}, i64 {byte}, i64 {}",
                    OptionItem::NO_BYTE
                ));
                self.store(dst, 0, &value);
            }
            Output::Result(payload) => {
                let (member, variant) = program
                    .aliases
                    .variant(RUST_ERROR, "Code", &(0..0))
                    .map_err(|e| e.message)?;
                let error = ((member.tag() as usize) << 16) | (variant + 1);

                // The bridge writes either ok or err. Reuse the header for err
                // until we know which payload to keep.
                let out = self.ptr(dst);
                self.clear(&out, 2);
                if !matches!(payload, Payload::Array(_)) {
                    params.push(("ptr", self.addr(&out, 1)));
                }
                params.push(("ptr", out));
                let failed = self.rust_status(symbol, &params);
                let err = self.load(dst, 0);
                let ok = self.load(dst, 1);
                let value = self.value(format!("select i1 {failed}, i64 {err}, i64 {ok}"));
                let header = self.value(format!("select i1 {failed}, i64 {error}, i64 0"));
                self.store(dst, 0, &header);
                self.store(dst, 1, &value);
            }
        }
        Ok(())
    }

    fn rust_pointer(&mut self, local: LocalId) -> String {
        let ptr = self.ptr(local);
        self.value(format!("load ptr, ptr {ptr}"))
    }

    fn rust_call(&mut self, symbol: &str, ret: &str, params: &[(&str, String)]) -> String {
        let types = params
            .iter()
            .map(|(ty, _)| *ty)
            .collect::<Vec<_>>()
            .join(", ");
        let args = params
            .iter()
            .map(|(ty, arg)| format!("{ty} {arg}"))
            .collect::<Vec<_>>()
            .join(", ");
        self.declare(format!("declare {ret} @{symbol}({types})"));
        format!("call {ret} @{symbol}({args})")
    }

    fn rust_status(&mut self, symbol: &str, params: &[(&str, String)]) -> String {
        self.declare("declare void @abort()");
        self.declare(
            r#"define internal i1 @alu_rust_status(i8 %status) {
  %valid = icmp ult i8 %status, 2
  br i1 %valid, label %done, label %invalid
invalid:
  call void @abort()
  unreachable
done:
  %bit = trunc i8 %status to i1
  ret i1 %bit
}"#,
        );
        let call = self.rust_call(symbol, "zeroext i8", params);
        let status = self.value(call);
        self.value(format!("call i1 @alu_rust_status(i8 {status})"))
    }

    fn rust_visitor(&mut self, visitor: Visitor) -> &'static str {
        let (name, ret, extra, reply) = match visitor {
            Visitor::Bool => (
                "@alu_rust_visit_bool",
                "i1",
                "",
                r#"  %value = load i64, ptr %out
  %keep = icmp ne i64 %value, 0
  ret i1 %keep"#,
            ),
            Visitor::Result => (
                "@alu_rust_visit_result",
                "i8",
                ", ptr %code",
                r#"  %error_ptr = getelementptr i8, ptr %out, i64 2
  %error = load i8, ptr %error_ptr
  %ok = icmp eq i8 %error, 0
  %payload = getelementptr i64, ptr %out, i64 1
  %value = load i64, ptr %payload
  br i1 %ok, label %success, label %failure
success:
  %keep = icmp ne i64 %value, 0
  %status = zext i1 %keep to i8
  ret i8 %status
failure:
  %err = trunc i64 %value to i32
  store i32 %err, ptr %code
  ret i8 2"#,
            ),
        };
        self.declare(format!(
            r#"define internal zeroext {ret} {name}(ptr %slot, i32 %input{extra}) {{
  %arg = alloca i64, align 8
  %out = alloca [2 x i64], align 8
  %wide = zext i32 %input to i64
  store i64 %wide, ptr %arg
  %context = load ptr, ptr %slot
  %method_ptr = getelementptr i64, ptr %slot, i64 1
  %method = load ptr, ptr %method_ptr
  call void %method(ptr %out, ptr %context, ptr %arg)
{reply}
}}"#
        ));
        name
    }
}
