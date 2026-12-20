use super::*;

// Every slot is a sequence of eight-byte words. The public edges (platform,
// Rust and firmware) convert to the target ABI before crossing it.
impl Function<'_> {
    pub(super) fn ty(&self, x: LocalId) -> Ty {
        self.body.locals[x].0
    }
    pub(super) fn words(&self, ty: Ty) -> usize {
        use ResultShape as R;
        match ty {
            Ty::Bytes
            | Ty::Text
            | Ty::ByteArray
            | Ty::Arguments
            | Ty::TextParts
            | Ty::Union(_)
            | Ty::SelectedStorage(_, crate::ownership::Access::Shared)
            | Ty::RecordSlice(_)
            | Ty::Optional(OptionItem::View(_)) => 2,
            Ty::Buffer(_) => 3,
            Ty::SlicePair => 4,
            Ty::ResultPair(pair) => pair.types().into_iter().map(|t| self.words(t)).sum(),
            Ty::Fields(r, _) => self.program.aliases.records.get(r).fields.len().max(1),
            Ty::Record(r) => self
                .program
                .aliases
                .records
                .get(r)
                .fields
                .iter()
                .map(|f| self.words(f.ty))
                .sum::<usize>()
                .max(1),
            Ty::RecoveryPair(r, _) => 2 + self.words(Ty::Record(r)),
            Ty::Error(e) | Ty::BorrowedError(e) => 1 + self.error_words(e),
            Ty::Result(shape, e) => {
                let payload = match shape {
                    R::Recovery(r, v) => {
                        1 + self.words(Ty::Record(r))
                            + if matches!(v, RecoveryValue::Storage(_)) {
                                3
                            } else {
                                1
                            }
                    }
                    R::Record(r) => self.words(Ty::Record(r)) + usize::from(e.owns()),
                    R::Buffer(_) => 3 + usize::from(e.owns()),
                    R::Text | R::Union(_) => 2,
                    R::Nested(_, errors) => 1 + self.error_words(errors).max(2),
                    R::Payload(errors) => self.error_words(errors),
                    _ => 1,
                };
                1 + payload.max(self.error_words(e))
            }
            _ => 1,
        }
    }
    fn error_words(&self, e: Errors) -> usize {
        let mut width = 1 + usize::from(e.paired());
        let aliases = &self.program.aliases;
        for (member, _, variants) in aliases.enums() {
            if !e.contains(member) || aliases.leaf(member) {
                continue;
            }
            for i in 0..variants.len() {
                if let Some(payload) = aliases.payload(member, i) {
                    use crate::recover::{CleanupOwner, Field};
                    let value = match payload.first {
                        Field::Record(r) => self.words(Ty::Record(r)),
                        Field::Owner(CleanupOwner::Buffer(_)) => 3,
                        Field::Owner(CleanupOwner::Record(id)) => aliases
                            .records
                            .all()
                            .nth(id)
                            .unwrap()
                            .fields
                            .iter()
                            .map(|f| self.words(f.ty))
                            .sum::<usize>()
                            .max(1),
                        _ => 1,
                    };
                    width = width.max(value + usize::from(payload.second.is_some()));
                }
            }
        }
        width
    }
    pub(super) fn ptr(&self, x: LocalId) -> String {
        format!("%{}", local(x))
    }
    pub(super) fn addr(&mut self, base: &str, word: usize) -> String {
        if word == 0 {
            return base.into();
        }
        if self.mlir() {
            self.value(format!(
                "llvm.getelementptr {base}[{word}] : (!llvm.ptr) -> !llvm.ptr, i64"
            ))
        } else {
            self.value(format!("getelementptr i64, ptr {base}, i64 {word}"))
        }
    }
    pub(super) fn load(&mut self, x: LocalId, word: usize) -> String {
        let p = self.addr(&self.ptr(x), word);
        self.read_word(&p)
    }
    pub(super) fn store(&mut self, x: LocalId, word: usize, v: &str) {
        let p = self.addr(&self.ptr(x), word);
        self.write_word(&p, v);
    }
    pub(super) fn deref(&mut self, p: &str, word: usize) -> String {
        let p = self.addr(p, word);
        let bits = self.read_word(&p);
        if self.mlir() {
            self.value(format!("llvm.inttoptr {bits} : i64 to !llvm.ptr"))
        } else {
            self.value(format!("inttoptr i64 {bits} to ptr"))
        }
    }
    pub(super) fn put_ptr(&mut self, p: &str, word: usize, v: &str) {
        let p = self.addr(p, word);
        let bits = self.address_bits(v);
        self.write_word(&p, &bits);
    }
    pub(super) fn copy(&mut self, dst: &str, src: &str, n: usize) {
        if dst != src {
            self.move_bytes(dst, src, 8 * n, true);
        }
    }
    pub(super) fn clear(&mut self, dst: &str, n: usize) {
        self.fill(dst, 0, 8 * n);
    }
    pub(super) fn alloca(&mut self, bytes: usize) -> String {
        let name = self.fresh();
        self.alloc(&name, "i8", bytes.max(1));
        name
    }
    pub(super) fn forward(&mut self, dst: &str, ty: Ty, x: LocalId) {
        let from = self.ty(x);
        if matches!(ty, Ty::Receiver(..) | Ty::SelfRef(..)) && matches!(from, Ty::Record(_)) {
            self.put_ptr(dst, 0, &self.ptr(x));
            return;
        }
        let count = self.words(ty);
        let n = count.min(self.words(from));
        self.copy(dst, &self.ptr(x), n);
        if n < count {
            let end = self.addr(dst, n);
            self.clear(&end, count - n);
        }
    }
}
