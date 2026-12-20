use super::*;
use crate::moves::ArrayInit;

const OVERFLOW: u32 = 5;
const BOUNDS_ERROR: u32 = 6;

impl Function<'_> {
    pub(super) fn scalar_op(&mut self, inst: &Instruction) -> Result<bool, String> {
        let dst = inst.dest;
        match inst.op {
            Op::Constant(n) => {
                let bits = self.ty(dst).signed_value(n).map_or(n as u64, |v| v as u64);
                self.store(dst, 0, &bits.to_string());
            }
            Op::Not(x) => {
                let x = self.load(x, 0);
                let value = self.binary(IntOp::Xor, 64, &x, 1);
                self.store(dst, 0, &value);
            }
            Op::Binary(op, a, b) => {
                let value = self.integer_binary(op, a, b);
                self.store(dst, 0, &value);
            }
            Op::FloatBinary(op, a, b) => {
                let value = self.float_binary(op, a, b);
                self.store(dst, 0, &value);
            }
            Op::CheckedAdd(a, b) => self.checked_add(dst, a, b),
            Op::WrappingAdd(a, b) => {
                let width = self.ty(a).unsigned_bits().unwrap();
                let x = self.integer_operand(a, width);
                let y = self.integer_operand(b, width);
                let value = self.binary(IntOp::WrappingAdd, width, &x, y);
                let word = self.extend_unsigned(width, value);
                self.store(dst, 0, &word);
            }
            Op::Bits(bits, a, b) => {
                let width = self.ty(a).unsigned_bits().unwrap();
                let x = self.integer_operand(a, width);
                let y = self.integer_operand(b, width);
                let ty = format!("i{width}");
                let value = match bits {
                    Bits::And => self.binary(IntOp::And, width, &x, y),
                    Bits::Or => self.binary(IntOp::Or, width, &x, y),
                    Bits::Xor => self.binary(IntOp::Xor, width, &x, y),
                    Bits::Left => self.binary(IntOp::Shl, width, &x, y),
                    Bits::Right => self.binary(IntOp::Shr, width, &x, y),
                    Bits::RotateLeft if self.mlir() => self.value(format!(r#"llvm.call_intrinsic "llvm.fshl.{ty}"({x}, {x}, {y}) : ({ty}, {ty}, {ty}) -> {ty}"#)),
                    Bits::RotateLeft => self.value(format!("call {ty} @llvm.fshl.{ty}({ty} {x}, {ty} {x}, {ty} {y})")),
                };
                let word = self.extend_unsigned(width, value);
                self.store(dst, 0, &word);
            }
            Op::Convert(conversion, x) => {
                let mut value = self.load(x, 0);
                if conversion == Conversion::LowByte {
                    value = self.binary(IntOp::And, 64, &value, 255);
                }
                self.store(dst, 0, &value);
            }
            Op::ByteRef(base, index) => {
                let ptr = match index {
                    ByteIndex::First => self.data_ptr(base),
                    ByteIndex::At(i) => self.element_ptr(base, i, 1),
                };
                self.put_ptr(&self.ptr(dst), 0, &ptr);
            }
            Op::LoadRef(x) => {
                let ptr = self.data_ptr(x);
                if matches!(self.ty(x), Ty::SelectedField(..)) {
                    self.copy(&self.ptr(dst), &ptr, 1);
                } else {
                    let value = self.load_byte(&ptr);
                    self.store(dst, 0, &value);
                }
            }
            Op::StoreRef(x, value) => {
                let ptr = self.data_ptr(x);
                if matches!(self.ty(x), Ty::SelectedField(..)) {
                    self.copy(&ptr, &self.ptr(value), 1);
                } else {
                    self.store_byte(&ptr, value);
                }
                self.store(dst, 0, "0");
            }
            Op::GetByte(base, index) => {
                let data = self.data_ptr(base);
                let len = self.load(base, 1);
                let i = self.load(index, 0);
                if self.mlir() {
                    let byte = self.fresh();
                    let failed = self.fresh();
                    self.emit(format!(
                        "{byte}, {failed} = alunan.get {data}, {i}, {len} : !llvm.ptr"
                    ));
                    let word = self.cast(&byte, 8, 64);
                    self.store_checked(dst, &failed, BOUNDS_ERROR, &word);
                    return Ok(true);
                }
                let failed = self.binary(IntOp::Uge, 64, &i, &len);
                // The unchecked address can be outside the allocation, even for an empty slice.
                let ptr = self.value(format!("getelementptr i8, ptr {data}, i64 {i}"));
                let zero = self.literal(&[0]);
                let safe = self.value(format!("select i1 {failed}, ptr {zero}, ptr {ptr}"));
                let byte = self.load_byte(&safe);
                self.store_checked(dst, &failed, BOUNDS_ERROR, &byte);
            }
            Op::Len(x) => {
                let len = self.load(x, 1);
                self.store(dst, 0, &len);
            }
            Op::Index(base, index) if self.ty(base) == Ty::Arguments => {
                self.runtime(
                    "argument",
                    &[self.ptr(dst), self.ptr(base), self.ptr(index)],
                );
            }
            Op::Index(base, index) => {
                if let Some(element) = self.ty(base).literal_element() {
                    let words = self.words(element);
                    let ptr = self.element_ptr(base, index, words * 8);
                    self.copy_bytes(&self.ptr(dst), &ptr, words * 8);
                } else {
                    let byte = if self.mlir() {
                        let data = self.data_ptr(base);
                        let i = self.load(index, 0);
                        let length = self.load(base, 1);
                        let byte =
                            self.value(format!("alunan.byte {data}, {i}, {length} : !llvm.ptr"));
                        self.cast(&byte, 8, 64)
                    } else {
                        let ptr = self.element_ptr(base, index, 1);
                        self.load_byte(&ptr)
                    };
                    self.store(dst, 0, &byte);
                }
            }
            Op::Store(base, index, item) => {
                if let ty @ Ty::Record(_) = self.ty(item) {
                    let words = self.words(ty);
                    let ptr = self.element_ptr(base, index, words * 8);
                    self.copy_bytes(&ptr, &self.ptr(item), words * 8);
                } else {
                    let ptr = self.element_ptr(base, index, 1);
                    self.store_byte(&ptr, item);
                }
                self.store(dst, 0, "0");
            }
            Op::Slice(base, start, end) => {
                let data = self.data_ptr(base);
                let start = self.load(start, 0);
                let end = self.load(end, 0);
                let (ptr, len) = if self.mlir() {
                    let limit = self.load(base, 1);
                    let ptr = self.fresh();
                    let len = self.fresh();
                    self.emit(format!(
                        "{ptr}, {len} = alunan.slice {data}, {limit}, {start}, {end} : !llvm.ptr"
                    ));
                    (ptr, len)
                } else {
                    let ptr = self.value(format!("getelementptr i8, ptr {data}, i64 {start}"));
                    (ptr, self.binary(IntOp::Sub, 64, &end, &start))
                };
                self.store_slice(dst, &ptr, &len);
            }
            Op::Array(init, n) => {
                let ptr = self.storage(n);
                match init {
                    ArrayInit::Fill(byte) => self.fill(&ptr, byte, n),
                    ArrayInit::Copy(src) => {
                        let data = self.data_ptr(src);
                        self.copy_bytes(&ptr, &data, n);
                    }
                }
                self.store_slice(dst, &ptr, &n.to_string());
            }
            Op::SliceLiteral(ref parts) => {
                if parts.is_empty() {
                    self.clear(&self.ptr(dst), 2);
                } else {
                    let words = self.words(self.ty(dst).literal_element().unwrap());
                    let ptr = self.alloca(parts.len() * words * 8);
                    for (i, &part) in parts.iter().enumerate() {
                        let entry = self.addr(&ptr, i * words);
                        self.copy(&entry, &self.ptr(part), words);
                    }
                    self.store_slice(dst, &ptr, &parts.len().to_string());
                }
            }
            Op::Bytes(ref bytes) => {
                let ptr = self.literal(bytes);
                self.store_slice(dst, &ptr, &bytes.len().to_string());
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn integer_binary(&mut self, op: Binary, a: LocalId, b: LocalId) -> String {
        let ty = self.ty(a);
        let width = match ty {
            Ty::Int => current().bits,
            _ => ty.unsigned_bits().unwrap_or(64),
        };
        let x = self.integer_operand(a, width);
        let y = self.integer_operand(b, width);
        let signed = ty.sign_bit().is_some();
        let (instruction, result_width) = match op {
            Binary::Add => (IntOp::Add, width),
            Binary::Sub => (IntOp::Sub, width),
            Binary::Mul => (IntOp::Mul, width),
            Binary::Div | Binary::Rem if current().backend == Backend::Thumb => {
                let value = self.thumb_divide(op, width, &x, &y);
                return self.extend_unsigned(width, value);
            }
            Binary::Div => (IntOp::Div, width),
            Binary::Rem => (IntOp::Rem, width),
            Binary::Eq => (IntOp::Eq, 1),
            Binary::Ne => (IntOp::Ne, 1),
            Binary::Lt if signed => (IntOp::Slt, 1),
            Binary::Le if signed => (IntOp::Sle, 1),
            Binary::Gt if signed => (IntOp::Sgt, 1),
            Binary::Ge if signed => (IntOp::Sge, 1),
            Binary::Lt => (IntOp::Ult, 1),
            Binary::Le => (IntOp::Ule, 1),
            Binary::Gt => (IntOp::Ugt, 1),
            Binary::Ge => (IntOp::Uge, 1),
        };
        let value = self.binary(instruction, width, &x, y);
        self.extend_unsigned(result_width, value)
    }

    // The EABI division routines have no stack records for the board's linked stack check.
    // Shift one dividend bit into the remainder per iteration. Before subtraction the
    // remainder is at most the dividend prefix, so it still fits the operand width.
    fn thumb_divide(&mut self, op: Binary, width: u32, x: &str, y: &str) -> String {
        let p = format!("div.{}", x.trim_start_matches('%'));
        let ty = format!("i{width}");
        let high = width - 1;
        if self.mlir() {
            let zero = self.operand("0", &ty);
            let one = self.operand("1", &ty);
            let high = self.operand(&high.to_string(), &ty);
            let limit = self.operand(&width.to_string(), &ty);
            let q = self.fresh();
            let r = self.fresh();
            self.emit(format!("{q}, {r}, %{p}.rest = scf.for %{p}.i = {zero} to {limit} step {one} iter_args(%{p}.q = {zero}, %{p}.r = {zero}, %{p}.x = {x}) -> ({ty}, {ty}, {ty}) : {ty} {{
    %{p}.bit = arith.shrui %{p}.x, {high} : {ty}
    %{p}.next = arith.shli %{p}.x, {one} : {ty}
    %{p}.twice = arith.shli %{p}.r, {one} : {ty}
    %{p}.prefix = arith.ori %{p}.twice, %{p}.bit : {ty}
    %{p}.ge = arith.cmpi uge, %{p}.prefix, {y} : {ty}
    %{p}.take = arith.select %{p}.ge, {y}, {zero} : {ty}
    %{p}.rem = arith.subi %{p}.prefix, %{p}.take overflow<nuw> : {ty}
    %{p}.out = arith.extui %{p}.ge : i1 to {ty}
    %{p}.shift = arith.shli %{p}.q, {one} : {ty}
    %{p}.quot = arith.ori %{p}.shift, %{p}.out : {ty}
    scf.yield %{p}.quot, %{p}.rem, %{p}.next : {ty}, {ty}, {ty}
  }}"));
            return if op == Binary::Div { q } else { r };
        }
        self.emit(format!(
            "br label %{p}.start
{p}.start:
  br label %{p}.step
{p}.step:
  %{p}.n = phi i32 [ {width}, %{p}.start ], [ %{p}.left, %{p}.step ]
  %{p}.x = phi {ty} [ {x}, %{p}.start ], [ %{p}.next, %{p}.step ]
  %{p}.q = phi {ty} [ 0, %{p}.start ], [ %{p}.quot, %{p}.step ]
  %{p}.r = phi {ty} [ 0, %{p}.start ], [ %{p}.rem, %{p}.step ]
  %{p}.bit = lshr {ty} %{p}.x, {high}
  %{p}.next = shl {ty} %{p}.x, 1
  %{p}.twice = shl nuw {ty} %{p}.r, 1
  %{p}.prefix = or {ty} %{p}.twice, %{p}.bit
  %{p}.ge = icmp uge {ty} %{p}.prefix, {y}
  %{p}.take = select i1 %{p}.ge, {ty} {y}, {ty} 0
  %{p}.rem = sub nuw {ty} %{p}.prefix, %{p}.take
  %{p}.out = zext i1 %{p}.ge to {ty}
  %{p}.shift = shl nuw {ty} %{p}.q, 1
  %{p}.quot = or {ty} %{p}.shift, %{p}.out
  %{p}.left = sub nuw i32 %{p}.n, 1
  %{p}.done = icmp eq i32 %{p}.left, 0
  br i1 %{p}.done, label %{p}.end, label %{p}.step
{p}.end:"
        ));
        let result = if op == Binary::Div { "quot" } else { "rem" };
        format!("%{p}.{result}")
    }

    fn bitcast_float(&mut self, v: &str, to_float: bool) -> String {
        let f = if self.mlir() { "f64" } else { "double" };
        let (from, to) = if to_float { ("i64", f) } else { (f, "i64") };
        if self.mlir() {
            self.value(format!("arith.bitcast {v} : {from} to {to}"))
        } else {
            self.value(format!("bitcast {from} {v} to {to}"))
        }
    }

    fn float_binary(&mut self, op: Binary, a: LocalId, b: LocalId) -> String {
        let x = self.load(a, 0);
        let y = self.load(b, 0);
        let x = self.bitcast_float(&x, true);
        let y = self.bitcast_float(&y, true);
        let pred = match op {
            Binary::Add | Binary::Sub => {
                let op = if op == Binary::Add { "add" } else { "sub" };
                let value = if self.mlir() {
                    self.value(format!("arith.{op}f {x}, {y} : f64"))
                } else {
                    self.value(format!("f{op} double {x}, {y}"))
                };
                return self.bitcast_float(&value, false);
            }
            Binary::Lt => "olt",
            Binary::Le => "ole",
            Binary::Gt => "ogt",
            Binary::Ge => "oge",
            Binary::Eq => "oeq",
            Binary::Ne => "une",
            Binary::Mul | Binary::Div | Binary::Rem => unreachable!("unsigned operation"),
        };
        let cmp = if self.mlir() {
            self.value(format!("arith.cmpf {pred}, {x}, {y} : f64"))
        } else {
            self.value(format!("fcmp {pred} double {x}, {y}"))
        };
        self.cast(&cmp, 1, 64)
    }

    fn checked_add(&mut self, dst: LocalId, a: LocalId, b: LocalId) {
        let x = self.load(a, 0);
        let y = self.load(b, 0);
        let (sum, failed) = if self.ty(a).unsigned_bits() == Some(64) {
            if self.mlir() {
                let sum = self.fresh();
                let failed = self.fresh();
                self.emit(format!(
                    "{sum}, {failed} = arith.addui_extended {x}, {y} : i64, i1"
                ));
                (sum, failed)
            } else {
                let pair = self.value(format!(
                    "call {{ i64, i1 }} @llvm.uadd.with.overflow.i64(i64 {x}, i64 {y})"
                ));
                let sum = self.value(format!("extractvalue {{ i64, i1 }} {pair}, 0"));
                let failed = self.value(format!("extractvalue {{ i64, i1 }} {pair}, 1"));
                (sum, failed)
            }
        } else {
            let sum = self.binary(IntOp::Add, 64, &x, &y);
            let failed = self.binary(IntOp::Ugt, 64, &sum, u32::MAX);
            (sum, failed)
        };
        let value = self.select(failed.as_str(), 0, sum);
        self.store_checked(dst, &failed, OVERFLOW, &value);
    }

    fn store_checked(&mut self, dst: LocalId, failed: &str, error: u32, value: &str) {
        let header = self.select(failed, error << 16, 0);
        self.store(dst, 0, &header);
        self.store(dst, 1, value);
    }

    fn integer_operand(&mut self, id: LocalId, width: u32) -> String {
        let word = self.load(id, 0);
        self.cast(&word, 64, width)
    }

    fn extend_unsigned(&mut self, width: u32, value: String) -> String {
        self.cast(&value, width, 64)
    }

    fn data_ptr(&mut self, base: LocalId) -> String {
        self.deref(&self.ptr(base), 0)
    }

    // Fixed arenas can place a record at any byte offset.
    fn copy_bytes(&mut self, dst: &str, src: &str, bytes: usize) {
        self.move_bytes(dst, src, bytes, false);
    }

    fn element_ptr(&mut self, base: LocalId, index: LocalId, stride: usize) -> String {
        let data = self.data_ptr(base);
        let i = self.load(index, 0);
        if self.mlir() {
            return self.value(format!("llvm.getelementptr {data}[{i}] : (!llvm.ptr, i64) -> !llvm.ptr, !llvm.array<{stride} x i8>"));
        }
        self.value(format!(
            "getelementptr [{stride} x i8], ptr {data}, i64 {i}"
        ))
    }

    fn store_slice(&mut self, dst: LocalId, ptr: &str, len: &str) {
        self.put_ptr(&self.ptr(dst), 0, ptr);
        self.store(dst, 1, len);
    }

    fn load_byte(&mut self, ptr: &str) -> String {
        let byte = if self.mlir() {
            self.value(format!("llvm.load {ptr} : !llvm.ptr -> i8"))
        } else {
            self.value(format!("load i8, ptr {ptr}, align 1"))
        };
        self.cast(&byte, 8, 64)
    }

    fn store_byte(&mut self, ptr: &str, byte: LocalId) {
        let byte = self.integer_operand(byte, 8);
        if self.mlir() {
            self.emit(format!("llvm.store {byte}, {ptr} : i8, !llvm.ptr"));
        } else {
            self.emit(format!("store i8 {byte}, ptr {ptr}, align 1"));
        }
    }
}
