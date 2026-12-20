use super::*;

impl Function<'_> {
    fn field(&mut self, src: LocalId, index: usize) -> String {
        let ty = self.ty(src);
        let mut base = self.ptr(src);
        match ty {
            Ty::Fields(..) => return self.deref(&base, index),
            Ty::Receiver(..) | Ty::SelfRef(..) => base = self.deref(&base, 0),
            _ => {}
        }
        let fields = &self
            .program
            .aliases
            .records
            .get(ty.record().unwrap())
            .fields;
        self.addr(
            &base,
            fields[..index].iter().map(|f| self.words(f.ty)).sum(),
        )
    }
    fn place(&mut self, p: Place) -> String {
        match p.field {
            Some(i) => self.field(p.local, i),
            None if matches!(self.ty(p.local), Ty::SelectedStorage(..)) => {
                self.deref(&self.ptr(p.local), 0)
            }
            None => self.ptr(p.local),
        }
    }
    pub(super) fn storage(&mut self, n: usize) -> String {
        if self.module.reserve == 0 && current().backend != Backend::Thumb {
            return self.alloca(n);
        }
        let ptr = self.fresh();
        if self.mlir() {
            let offset = self.offset;
            writeln!(
                self.allocas,
                "  {ptr} = llvm.getelementptr %frame[{offset}] : (!llvm.ptr) -> !llvm.ptr, i8"
            )
            .unwrap();
        } else {
            writeln!(
                self.allocas,
                "  {ptr} = getelementptr i8, ptr %frame, i64 {}",
                self.offset
            )
            .unwrap();
        }
        self.offset += n.max(1);
        ptr
    }
    pub(super) fn memory(&mut self, inst: &Instruction) -> Result<bool, String> {
        let id = inst.dest;
        let dst = self.ptr(id);
        let ty = self.ty(id);
        match inst.op {
            Op::Copy(x)
            | Op::Take(x)
            | Op::MoveBuffer(x)
            | Op::OpenArena(x)
            | Op::BufferView(x) => self.forward(&dst, ty, x),
            Op::Record(ref fields) => {
                let mut offset = 0;
                for &x in fields {
                    let p = self.addr(&dst, offset);
                    let n = self.words(self.ty(x));
                    self.copy(&p, &self.ptr(x), n);
                    offset += n;
                }
                if fields.is_empty() {
                    self.store(id, 0, "0")
                }
            }
            Op::Field(x, i) | Op::FieldView(x, i) => {
                let p = self.field(x, i);
                self.copy(&dst, &p, self.words(ty));
            }
            Op::LendFields(x, ref fields) => {
                for &i in fields {
                    let p = self.field(x, i);
                    self.put_ptr(&dst, i, &p);
                }
            }
            Op::FieldAddress(x, i) => {
                let p = self.field(x, i);
                self.put_ptr(&dst, 0, &p);
            }
            Op::StoreField(x, i, v) => {
                let p = self.field(x, i);
                self.copy(&p, &self.ptr(v), self.words(self.ty(v)));
            }
            Op::FixedArena(n) => {
                let buf = self.storage(n);
                let arena = self.alloca(24);
                self.put_ptr(&arena, 0, &buf);
                let size = self.addr(&arena, 1);
                self.write_word(&size, &n.to_string());
                let used = self.addr(&arena, 2);
                self.clear(&used, 1);
                self.put_ptr(&dst, 0, &arena);
            }
            Op::Reset(x) => {
                let arena = self.deref(&self.ptr(x), 0);
                let used = self.addr(&arena, 2);
                self.clear(&used, 1);
                self.store(id, 0, "0");
            }
            Op::EmptyBuffer => self.runtime("empty", &[dst]),
            Op::Free { buffer, allocator } => {
                self.runtime("release", &[self.ptr(buffer), self.ptr(allocator)]);
                self.store(id, 0, "0");
            }
            Op::Clear(p) => {
                let buf = self.place(p);
                let len = self.addr(&buf, 1);
                self.clear(&len, 1);
                self.store(id, 0, "0");
            }
            Op::Swap([a, b]) => {
                let a = self.place(a);
                let b = self.place(b);
                let tmp = self.alloca(24);
                self.copy(&tmp, &a, 3);
                self.copy(&a, &b, 3);
                self.copy(&b, &tmp, 3);
                self.store(id, 0, "0");
            }
            Op::Append {
                buffer,
                bytes,
                allocator,
            } => {
                let p = self.place(buffer);
                let a = allocator
                    .map(|x| self.ptr(x))
                    .unwrap_or_else(|| "null".into());
                if matches!(self.ty(bytes), Ty::Record(_)) {
                    let stride = self.alloca(8);
                    self.write_word(&stride, &(8 * self.words(self.ty(bytes))).to_string());
                    self.runtime("append_record", &[dst, p, self.ptr(bytes), stride, a]);
                } else {
                    self.runtime("append", &[dst, p, self.ptr(bytes), a]);
                }
            }
            Op::Concat(x, a) => self.runtime("concat", &[dst, self.ptr(x), self.ptr(a)]),
            Op::Utf8(x) => self.runtime("utf8", &[dst, self.ptr(x)]),
            Op::Utf8Offset(x) => {
                let v = self.load(x, 1);
                self.store(id, 0, &v);
            }
            Op::Utf8Incomplete(x) => {
                let h = self.load(x, 0);
                let tag = self.binary(IntOp::And, 64, &h, 16711680);
                let pred = self.binary(IntOp::Eq, 64, &tag, 16711680);
                self.store_test(id, pred);
            }
            Op::MatchesPath(pattern, name) => {
                self.runtime("matches_path", &[dst, self.ptr(name), self.ptr(pattern)])
            }
            Op::SliceText(x, start, end) => self.runtime(
                "slice_text",
                &[dst, self.ptr(x), self.ptr(start), self.ptr(end)],
            ),
            Op::FindText(x, needle) => {
                self.runtime("find_text", &[dst, self.ptr(x), self.ptr(needle)])
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
