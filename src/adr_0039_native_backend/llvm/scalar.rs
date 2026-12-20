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
                let value = self.value(format!("xor i64 {x}, 1"));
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
                let value = self.value(format!("add i{width} {x}, {y}"));
                let word = self.extend_unsigned(width, value);
                self.store(dst, 0, &word);
            }
            Op::Bits(bits, a, b) => {
                let width = self.ty(a).unsigned_bits().unwrap();
                let x = self.integer_operand(a, width);
                let y = self.integer_operand(b, width);
                let ty = format!("i{width}");
                let value = self.value(match bits {
                    Bits::And => format!("and {ty} {x}, {y}"),
                    Bits::Or => format!("or {ty} {x}, {y}"),
                    Bits::Xor => format!("xor {ty} {x}, {y}"),
                    Bits::Left => format!("shl {ty} {x}, {y}"),
                    Bits::Right => format!("lshr {ty} {x}, {y}"),
                    Bits::RotateLeft => {
                        format!("call {ty} @llvm.fshl.{ty}({ty} {x}, {ty} {x}, {ty} {y})")
                    }
                });
                let word = self.extend_unsigned(width, value);
                self.store(dst, 0, &word);
            }
            Op::Convert(conversion, x) => {
                let mut value = self.load(x, 0);
                if conversion == Conversion::LowByte {
                    value = self.value(format!("and i64 {value}, 255"));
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
                let failed = self.value(format!("icmp uge i64 {i}, {len}"));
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
                    let ptr = self.element_ptr(base, index, 1);
                    let byte = self.load_byte(&ptr);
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
                let ptr = self.value(format!("getelementptr i8, ptr {data}, i64 {start}"));
                let len = self.value(format!("sub nuw i64 {end}, {start}"));
                self.store_slice(dst, &ptr, &len);
            }
            Op::Array(init, n) => {
                let ptr = self.storage(n);
                match init {
                    ArrayInit::Fill(byte) => self.emit(format!(
                        "call void @llvm.memset.p0.i64(ptr {ptr}, i8 {byte}, i64 {n}, i1 false)"
                    )),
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
            Binary::Add => ("add nuw", width),
            Binary::Sub => ("sub nuw", width),
            Binary::Mul => ("mul nuw", width),
            Binary::Div | Binary::Rem if current().backend == Backend::Thumb => {
                let value = self.thumb_divide(op, width, &x, &y);
                return self.extend_unsigned(width, value);
            }
            Binary::Div => ("udiv", width),
            Binary::Rem => ("urem", width),
            Binary::Eq => ("icmp eq", 1),
            Binary::Ne => ("icmp ne", 1),
            Binary::Lt if signed => ("icmp slt", 1),
            Binary::Le if signed => ("icmp sle", 1),
            Binary::Gt if signed => ("icmp sgt", 1),
            Binary::Ge if signed => ("icmp sge", 1),
            Binary::Lt => ("icmp ult", 1),
            Binary::Le => ("icmp ule", 1),
            Binary::Gt => ("icmp ugt", 1),
            Binary::Ge => ("icmp uge", 1),
        };
        let value = self.value(format!("{instruction} i{width} {x}, {y}"));
        self.extend_unsigned(result_width, value)
    }

    // The EABI division routines have no stack records for the board's linked stack check.
    // Shift one dividend bit into the remainder per iteration. Before subtraction the
    // remainder is at most the dividend prefix, so it still fits the operand width.
    fn thumb_divide(&mut self, op: Binary, width: u32, x: &str, y: &str) -> String {
        let p = format!("div.{}", x.trim_start_matches('%'));
        let ty = format!("i{width}");
        let high = width - 1;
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

    fn float_binary(&mut self, op: Binary, a: LocalId, b: LocalId) -> String {
        let x = self.load(a, 0);
        let y = self.load(b, 0);
        let x = self.value(format!("bitcast i64 {x} to double"));
        let y = self.value(format!("bitcast i64 {y} to double"));
        let pred = match op {
            Binary::Add | Binary::Sub => {
                let op = if op == Binary::Add { "fadd" } else { "fsub" };
                let value = self.value(format!("{op} double {x}, {y}"));
                return self.value(format!("bitcast double {value} to i64"));
            }
            Binary::Lt => "olt",
            Binary::Le => "ole",
            Binary::Gt => "ogt",
            Binary::Ge => "oge",
            Binary::Eq => "oeq",
            Binary::Ne => "une",
            Binary::Mul | Binary::Div | Binary::Rem => unreachable!("unsigned operation"),
        };
        let cmp = self.value(format!("fcmp {pred} double {x}, {y}"));
        self.value(format!("zext i1 {cmp} to i64"))
    }

    fn checked_add(&mut self, dst: LocalId, a: LocalId, b: LocalId) {
        let x = self.load(a, 0);
        let y = self.load(b, 0);
        let (sum, failed) = if self.ty(a).unsigned_bits() == Some(64) {
            let pair = self.value(format!(
                "call {{ i64, i1 }} @llvm.uadd.with.overflow.i64(i64 {x}, i64 {y})"
            ));
            let sum = self.value(format!("extractvalue {{ i64, i1 }} {pair}, 0"));
            let failed = self.value(format!("extractvalue {{ i64, i1 }} {pair}, 1"));
            (sum, failed)
        } else {
            let sum = self.value(format!("add nuw i64 {x}, {y}"));
            let failed = self.value(format!("icmp ugt i64 {sum}, {}", u32::MAX));
            (sum, failed)
        };
        let value = self.value(format!("select i1 {failed}, i64 0, i64 {sum}"));
        self.store_checked(dst, &failed, OVERFLOW, &value);
    }

    fn store_checked(&mut self, dst: LocalId, failed: &str, error: u32, value: &str) {
        let header = self.value(format!("select i1 {failed}, i64 {}, i64 0", error << 16));
        self.store(dst, 0, &header);
        self.store(dst, 1, value);
    }

    fn integer_operand(&mut self, id: LocalId, width: u32) -> String {
        let word = self.load(id, 0);
        if width == 64 {
            word
        } else {
            self.value(format!("trunc i64 {word} to i{width}"))
        }
    }

    fn extend_unsigned(&mut self, width: u32, value: String) -> String {
        if width == 64 {
            value
        } else {
            self.value(format!("zext i{width} {value} to i64"))
        }
    }

    fn data_ptr(&mut self, base: LocalId) -> String {
        self.deref(&self.ptr(base), 0)
    }

    // Fixed arenas can place a record at any byte offset.
    fn copy_bytes(&mut self, dst: &str, src: &str, bytes: usize) {
        self.emit(format!(
            "call void @llvm.memcpy.p0.p0.i64(ptr {dst}, ptr {src}, i64 {bytes}, i1 false)"
        ));
    }

    fn element_ptr(&mut self, base: LocalId, index: LocalId, stride: usize) -> String {
        let data = self.data_ptr(base);
        let i = self.load(index, 0);
        self.value(format!(
            "getelementptr [{stride} x i8], ptr {data}, i64 {i}"
        ))
    }

    fn store_slice(&mut self, dst: LocalId, ptr: &str, len: &str) {
        self.put_ptr(&self.ptr(dst), 0, ptr);
        self.store(dst, 1, len);
    }

    fn load_byte(&mut self, ptr: &str) -> String {
        let byte = self.value(format!("load i8, ptr {ptr}, align 1"));
        self.value(format!("zext i8 {byte} to i64"))
    }

    fn store_byte(&mut self, ptr: &str, byte: LocalId) {
        let byte = self.integer_operand(byte, 8);
        self.emit(format!("store i8 {byte}, ptr {ptr}, align 1"));
    }
}
