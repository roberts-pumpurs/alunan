//! Operations shared by the direct LLVM writer and the MLIR writer.
//! LLVM accepts immediate operands. MLIR represents each constant as SSA.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum IntOp {
    WrappingAdd,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Eq,
    Ne,
    Ult,
    Ule,
    Ugt,
    Uge,
    Slt,
    Sle,
    Sgt,
    Sge,
}

impl IntOp {
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::WrappingAdd => ("add", "addi"),
            Self::Add => ("add nuw", "addi"),
            Self::Sub => ("sub nuw", "subi"),
            Self::Mul => ("mul nuw", "muli"),
            Self::Div => ("udiv", "divui"),
            Self::Rem => ("urem", "remui"),
            Self::And => ("and", "andi"),
            Self::Or => ("or", "ori"),
            Self::Xor => ("xor", "xori"),
            Self::Shl => ("shl", "shli"),
            Self::Shr => ("lshr", "shrui"),
            Self::Eq => ("icmp eq", "eq"),
            Self::Ne => ("icmp ne", "ne"),
            Self::Ult => ("icmp ult", "ult"),
            Self::Ule => ("icmp ule", "ule"),
            Self::Ugt => ("icmp ugt", "ugt"),
            Self::Uge => ("icmp uge", "uge"),
            Self::Slt => ("icmp slt", "slt"),
            Self::Sle => ("icmp sle", "sle"),
            Self::Sgt => ("icmp sgt", "sgt"),
            Self::Sge => ("icmp sge", "sge"),
        }
    }
}

impl Function<'_> {
    pub(super) fn mlir(&self) -> bool {
        self.module.app.is_some()
    }

    pub(super) fn operand(&mut self, value: &str, ty: &str) -> String {
        if !self.mlir() || value.starts_with('%') {
            return value.into();
        }
        if value == "null" {
            return self.value("llvm.mlir.zero : !llvm.ptr");
        }
        if value.starts_with('@') {
            return self.value(format!("llvm.mlir.addressof {value} : !llvm.ptr"));
        }
        self.value(format!("arith.constant {value} : {ty}"))
    }

    pub(super) fn binary(&mut self, op: IntOp, width: u32, x: &str, y: impl ToString) -> String {
        let y = y.to_string();
        let (llvm, name) = op.names();
        if !self.mlir() {
            return self.value(format!("{llvm} i{width} {x}, {y}"));
        }
        let ty = format!("i{width}");
        let a = self.operand(x, &ty);
        let b = self.operand(&y, &ty);
        match op {
            IntOp::Add | IntOp::Sub | IntOp::Mul => {
                self.value(format!("arith.{name} {a}, {b} overflow<nuw> : {ty}"))
            }
            IntOp::WrappingAdd
            | IntOp::Shl
            | IntOp::Shr
            | IntOp::Div
            | IntOp::Rem
            | IntOp::And
            | IntOp::Or
            | IntOp::Xor => self.value(format!("arith.{name} {a}, {b} : {ty}")),
            _ => self.value(format!("arith.cmpi {name}, {a}, {b} : {ty}")),
        }
    }

    pub(super) fn select(&mut self, cond: &str, yes: impl ToString, no: impl ToString) -> String {
        let yes = self.operand(&yes.to_string(), "i64");
        let no = self.operand(&no.to_string(), "i64");
        if self.mlir() {
            self.value(format!("arith.select {cond}, {yes}, {no} : i64"))
        } else {
            self.value(format!("select i1 {cond}, i64 {yes}, i64 {no}"))
        }
    }

    pub(super) fn cast(&mut self, x: &str, from: u32, to: u32) -> String {
        if from == to {
            return x.into();
        }
        if self.mlir() {
            let op = if from < to { "extui" } else { "trunci" };
            self.value(format!("arith.{op} {x} : i{from} to i{to}"))
        } else {
            let op = if from < to { "zext" } else { "trunc" };
            self.value(format!("{op} i{from} {x} to i{to}"))
        }
    }

    pub(super) fn address_bits(&mut self, ptr: &str) -> String {
        if self.mlir() {
            let p = self.operand(ptr, "!llvm.ptr");
            self.value(format!("llvm.ptrtoint {p} : !llvm.ptr to i64"))
        } else {
            self.value(format!("ptrtoint ptr {ptr} to i64"))
        }
    }

    pub(super) fn read_word(&mut self, ptr: &str) -> String {
        if self.mlir() {
            self.value(format!(
                "llvm.load {ptr} {{alignment = 8 : i64}} : !llvm.ptr -> i64"
            ))
        } else {
            self.value(format!("load i64, ptr {ptr}, align 8"))
        }
    }

    pub(super) fn write_word(&mut self, ptr: &str, value: &str) {
        if self.mlir() {
            let value = self.operand(value, "i64");
            self.emit(format!(
                "llvm.store {value}, {ptr} {{alignment = 8 : i64}} : i64, !llvm.ptr"
            ));
        } else {
            self.emit(format!("store i64 {value}, ptr {ptr}, align 8"));
        }
    }

    pub(super) fn alloc(&mut self, name: &str, ty: &str, n: usize) {
        if self.mlir() {
            let count = self.fresh();
            writeln!(self.allocas, "  {count} = arith.constant {n} : i64\n  {name} = llvm.alloca {count} x {ty} {{alignment = 8 : i64}} : (i64) -> !llvm.ptr").unwrap();
        } else {
            writeln!(self.allocas, "  {name} = alloca {ty}, i64 {n}, align 8").unwrap();
        }
    }

    pub(super) fn fill(&mut self, dst: &str, byte: u8, bytes: usize) {
        if self.mlir() {
            let v = self.operand(&byte.to_string(), "i8");
            let n = self.operand(&bytes.to_string(), "i64");
            self.emit(format!("\"llvm.intr.memset\"({dst}, {v}, {n}) <{{isVolatile = false}}> : (!llvm.ptr, i8, i64) -> ()"));
        } else {
            self.emit(format!(
                "call void @llvm.memset.p0.i64(ptr {dst}, i8 {byte}, i64 {bytes}, i1 false)"
            ));
        }
    }

    pub(super) fn move_bytes(&mut self, dst: &str, src: &str, bytes: usize, overlap: bool) {
        let op = if overlap { "memmove" } else { "memcpy" };
        if self.mlir() {
            let n = self.operand(&bytes.to_string(), "i64");
            self.emit(format!("\"llvm.intr.{op}\"({dst}, {src}, {n}) <{{isVolatile = false}}> : (!llvm.ptr, !llvm.ptr, i64) -> ()"));
        } else {
            let align = if overlap { " align 8" } else { "" };
            self.emit(format!("call void @llvm.{op}.p0.p0.i64(ptr{align} {dst}, ptr{align} {src}, i64 {bytes}, i1 false)"));
        }
    }

    pub(super) fn block(&mut self, name: &str) {
        let prefix = if self.mlir() { "^" } else { "" };
        writeln!(self.code, "{prefix}{name}:").unwrap();
    }
    pub(super) fn jump(&mut self, dest: &str) {
        if self.mlir() {
            self.emit(format!("cf.br ^{dest}"));
        } else {
            self.emit(format!("br label %{dest}"));
        }
    }
    pub(super) fn branch(&mut self, test: &str, yes: &str, no: &str) {
        if self.mlir() {
            self.emit(format!("cf.cond_br {test}, ^{yes}, ^{no}"));
        } else {
            self.emit(format!("br i1 {test}, label %{yes}, label %{no}"));
        }
    }
}
