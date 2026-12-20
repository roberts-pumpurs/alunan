use super::*;
use crate::{patterns::Case, recover::IoVariant, stream::Failure};
use std::io::ErrorKind;

// Word zero holds the variant, error, two causes, two cause variants and
// two four-bit union members, in that order from the least significant bit.
const VARIANT: u64 = 0xffff;
const ERROR: u32 = 16;
const CAUSE: u32 = 24;
const UTF8_INCOMPLETE: u64 = 255;

struct Cause {
    error: u32,
    variant: u32,
    member: u32,
}

const FIRST: Cause = Cause {
    error: CAUSE,
    variant: 40,
    member: 56,
};
const SECOND: Cause = Cause {
    error: 32,
    variant: 48,
    member: 60,
};

impl Cause {
    fn fields(&self) -> [(u32, u32, u64); 3] {
        [
            (ERROR, self.error, 0xff),
            (0, self.variant, 0xff),
            (CAUSE, self.member, 0xf),
        ]
    }
}

fn header(member: Errors, variant: usize) -> u64 {
    (u64::from(member.tag()) << ERROR) | variant as u64
}

fn info_header(kind: InfoExit) -> u64 {
    header(Errors::PANIC, usize::from(kind == InfoExit::Raise))
}

fn failure_fields(failure: Failure) -> (u64, u64) {
    use Failure::*;
    let (member, value) = match failure {
        Utf8 {
            offset,
            incomplete: true,
        } => return (UTF8_INCOMPLETE << ERROR, offset as u64),
        Utf8 { offset, .. } => (Errors::UTF8, offset as u64),
        Panic(code) => (Errors::PANIC, u64::from(code)),
        Variant(e, index) => (e, index as u64),
        Read(_) | ReadCancelled | LineTooLong | ReadBinding => (Errors::READ, io_number(failure)),
        Write(_) | WriteCancelled | WriteClosed | WriteBinding => {
            (Errors::WRITE, io_number(failure))
        }
        OutOfMemory => (Errors::MEMORY, 0),
        Full => (Errors::FULL, 0),
        Overflow => (Errors::OVERFLOW, 0),
        BoundsError => (Errors::BOUNDS, 0),
    };
    (header(member, 0), value)
}

fn io_number(failure: Failure) -> u64 {
    use crate::adr_0069_compilation_targets::{Backend, current, maximum};
    use ErrorKind::*;
    use Failure::{
        LineTooLong, Read, ReadBinding, ReadCancelled, Write, WriteBinding, WriteCancelled,
        WriteClosed,
    };
    let max = maximum() as u64;
    let (darwin, linux, portable) = match failure {
        LineTooLong => return max,
        ReadBinding | WriteBinding => return max - 1,
        ReadCancelled | WriteCancelled => (89, 125, 11),
        WriteClosed => (9, 9, 12),
        Read(kind) | Write(kind) => match kind {
            PermissionDenied => (13, 13, 1),
            WouldBlock => (35, 11, 2),
            InvalidData => (92, 84, 3),
            BrokenPipe => (32, 32, 4),
            StorageFull => (28, 28, 5),
            QuotaExceeded => (69, 122, 6),
            Interrupted => (4, 4, 7),
            TimedOut => (60, 110, 8),
            ConnectionReset => (54, 104, 9),
            NotConnected => (57, 107, 10),
            WriteZero => return max - 2,
            Other => return 0,
            _ => unreachable!("unknown I/O constructor"),
        },
        _ => unreachable!("expected an I/O failure"),
    };
    match current().backend {
        Backend::Darwin => darwin,
        Backend::Linux(_) => linux,
        Backend::Thumb | Backend::Wasi(_) => portable,
    }
}

impl Function<'_> {
    pub(super) fn result_op(&mut self, inst: &Instruction) -> Result<bool, String> {
        let dest = inst.dest;
        match inst.op {
            Op::Ok(src) => {
                self.zero_result(dest);
                match self.ty(src) {
                    Ty::Union(_) => {
                        let tag = self.load(src, 1);
                        let value = self.load(src, 0);
                        self.store(dest, 0, &tag);
                        self.store(dest, 1, &value);
                    }
                    Ty::Error(_) | Ty::BorrowedError(_) => self.retag_enum(dest, src, 0),
                    _ => {
                        let words = self.words(self.ty(src)).min(self.words(self.ty(dest)) - 1);
                        self.transfer(dest, 1, src, 0, words);
                    }
                }
            }
            Op::Failure(failure) => {
                let (h, value) = failure_fields(failure);
                self.zero_result(dest);
                self.store(dest, 0, &h.to_string());
                self.store(dest, 1, &value.to_string());
            }
            Op::EnumError(src, member) => {
                let ordinal = self.load(src, 0);
                self.zero_result(dest);
                self.store(dest, 0, &header(member, 0).to_string());
                self.store(dest, 1, &ordinal);
            }
            Op::ScalarError(src, c) => {
                self.zero_result(dest);
                let h = self.first_field(dest, src, header(c.member, c.index + 1));
                self.store(dest, 0, &h);
            }
            Op::WrapError(src, c) => {
                let h = self.load(src, 0);
                let mut wrapped = self.move_fields(
                    &h,
                    FIRST.fields(),
                    header(c.member, c.index + 1).to_string(),
                );
                if matches!(self.ty(src), Ty::Error(e) | Ty::BorrowedError(e) | Ty::Result(_, e) if e.paired())
                {
                    wrapped = self.keep_second(&h, &wrapped);
                }
                if matches!(self.ty(src), Ty::Result(..)) {
                    let ok = self.error_is(&h, 0);
                    wrapped = self.value(format!("select i1 {ok}, i64 {h}, i64 {wrapped}"));
                }
                self.zero_result(dest);
                self.store(dest, 0, &wrapped);
                let words = self.words(self.ty(src)).min(self.words(self.ty(dest)));
                self.transfer(dest, 1, src, 1, words - 1);
            }
            Op::Recovery([owner, reason]) => {
                self.zero_result(dest);
                self.transfer(dest, 0, reason, 0, 2);
                self.transfer(dest, 2, owner, 0, self.words(self.ty(owner)));
            }
            Op::PairError([a, b], c) => {
                self.zero_result(dest);
                let h = self.first_field(dest, a, header(c.member, c.index + 1));
                let second = self.load(b, 0);
                let h = self.move_fields(&second, SECOND.fields(), h);
                self.store(dest, 0, &h);
                let offset = self.second_offset(self.ty(dest));
                self.transfer(dest, offset, b, 1, self.words(self.ty(b)) - 1);
            }
            Op::UnwrapError(src, index) => self.unwrap_error(dest, src, index),
            Op::IsCase(src, case) => {
                let test = self.case_test(src, case);
                self.store_test(dest, test);
            }
            Op::Payload(src) | Op::ReadSuccess(src) => self.payload(dest, src)?,
            Op::Inject(src, member) => {
                let value = self.load(src, 0);
                self.store(dest, 0, &value);
                self.store(dest, 1, &(member as u8).to_string());
            }
            Op::IsMember(src, group) => {
                let tag = self.load(src, 1);
                let test = self.one_of(&tag, group.members().map(|s| s as u64));
                self.store_test(dest, test);
            }
            Op::PanicCode(src) => {
                let code = self.load(src, 1);
                self.store(dest, 0, &code);
            }
            Op::SetInfoExit(src, kind) => {
                let code = self.load(src, 1);
                self.zero_result(dest);
                self.store(dest, 0, &info_header(kind).to_string());
                self.store(dest, 1, &code);
            }
            Op::IsInfoExit(src, kind) => {
                let h = self.load(src, 0);
                let test = self.variant_is(&h, info_header(kind));
                self.store_test(dest, test);
            }
            Op::NoView => {
                if self.ty(dest) == Ty::Optional(OptionItem::U8) {
                    self.store(dest, 0, &OptionItem::NO_BYTE.to_string());
                } else {
                    self.zero_result(dest);
                }
            }
            Op::IsSome(src) => {
                let none = if self.ty(src) == Ty::Optional(OptionItem::U8) {
                    OptionItem::NO_BYTE
                } else {
                    0
                };
                let value = self.load(src, 0);
                let test = self.value(format!("icmp ne i64 {value}, {none}"));
                self.store_test(dest, test);
            }
            Op::Pair([a, b]) => {
                let left = self.words(self.ty(a));
                self.transfer(dest, 0, a, 0, left);
                self.transfer(dest, left, b, 0, self.words(self.ty(b)));
            }
            Op::Part(src, index) => {
                let left = match self.ty(src) {
                    Ty::ResultPair(pair) => self.words(pair.types()[0]),
                    Ty::SlicePair => self.words(Ty::ByteArray),
                    _ => unreachable!("checked pair projection"),
                };
                self.transfer(dest, 0, src, index * left, self.words(self.ty(dest)));
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn zero_result(&mut self, dest: LocalId) {
        let ptr = self.ptr(dest);
        self.clear(&ptr, self.words(self.ty(dest)));
    }

    fn transfer(&mut self, dest: LocalId, to: usize, src: LocalId, from: usize, words: usize) {
        let dst = self.ptr(dest);
        let src = self.ptr(src);
        let dst = self.addr(&dst, to);
        let src = self.addr(&src, from);
        self.copy(&dst, &src, words);
    }

    fn second_offset(&self, ty: Ty) -> usize {
        // Cleanup and Both share the second field even when only Cleanup
        // carries a multiword owner in the first field.
        match ty {
            Ty::Result(shape, e) if e.owns() => 1 + self.words(shape.ty()),
            _ => 2,
        }
    }

    fn retag_enum(&mut self, dest: LocalId, src: LocalId, tag: u64) {
        let h = self.load(src, 0);
        let variant = self.value(format!("and i64 {h}, {VARIANT}"));
        let h = self.value(format!("or i64 {variant}, {tag}"));
        self.store(dest, 0, &h);
        let words = self.words(self.ty(src)).min(self.words(self.ty(dest)));
        self.transfer(dest, 1, src, 1, words - 1);
    }

    pub(super) fn payload(&mut self, dest: LocalId, src: LocalId) -> Result<(), String> {
        match (self.ty(src), self.ty(dest)) {
            (Ty::Optional(_) | Ty::Union(_), ty) => self.transfer(dest, 0, src, 0, self.words(ty)),
            (_, Ty::Union(_)) => {
                let h = self.load(src, 0);
                let tag = self.value(format!("and i64 {h}, {VARIANT}"));
                let value = self.load(src, 1);
                self.store(dest, 0, &value);
                self.store(dest, 1, &tag);
            }
            (_, Ty::Error(e) | Ty::BorrowedError(e)) => self.retag_enum(dest, src, header(e, 0)),
            _ => self.project(dest, src, 1),
        }
        Ok(())
    }

    fn project(&mut self, dest: LocalId, src: LocalId, offset: usize) {
        if matches!(self.ty(dest), Ty::SelfRef(..)) {
            let ptr = self.ptr(src);
            let field = self.addr(&ptr, offset);
            let address = self.value(format!("ptrtoint ptr {field} to i64"));
            self.store(dest, 0, &address);
        } else {
            self.transfer(dest, 0, src, offset, self.words(self.ty(dest)));
        }
    }

    fn first_field(&mut self, dest: LocalId, src: LocalId, h: u64) -> String {
        match self.ty(src) {
            Ty::Error(_) | Ty::BorrowedError(_) => {
                let cause = self.load(src, 0);
                self.transfer(dest, 1, src, 1, 1);
                self.move_fields(&cause, FIRST.fields(), h.to_string())
            }
            Ty::Union(_) => {
                let tag = self.load(src, 1);
                let cause = self.value(format!("shl i64 {tag}, {CAUSE}"));
                self.transfer(dest, 1, src, 0, 1);
                self.value(format!("or i64 {cause}, {h}"))
            }
            ty => {
                self.transfer(dest, 1, src, 0, self.words(ty));
                h.to_string()
            }
        }
    }

    fn unwrap_error(&mut self, dest: LocalId, src: LocalId, index: usize) {
        let from = self.ty(src);
        let to = self.ty(dest);
        if from.recovery().is_some() && !from.finish_recovery() {
            if index == 0 {
                self.project(dest, src, 2);
            } else {
                self.transfer(dest, 0, src, 0, 2);
            }
            return;
        }
        let offset = if index == 0 {
            1
        } else {
            self.second_offset(from)
        };
        match to {
            Ty::Error(e) | Ty::BorrowedError(e)
                if index == 0 && self.program.aliases.fieldless_enum(e) =>
            {
                self.store(dest, 0, &header(e, 0).to_string());
                self.transfer(dest, 1, src, 1, 1);
            }
            Ty::Error(_) | Ty::BorrowedError(_) | Ty::RecoveryPair(..) => {
                let h = self.load(src, 0);
                let cause = if index == 0 { &FIRST } else { &SECOND };
                let fields = cause.fields().map(|(from, to, mask)| (to, from, mask));
                let mut inner = self.move_fields(&h, fields, "0".into());
                if matches!(to, Ty::Error(e) | Ty::BorrowedError(e) if e.paired()) {
                    inner = self.keep_second(&h, &inner);
                }
                self.store(dest, 0, &inner);
                self.transfer(dest, 1, src, offset, self.words(to) - 1);
            }
            Ty::Union(_) => {
                let h = self.load(src, 0);
                let tag = self.extract_field(&h, CAUSE, 0xff);
                self.transfer(dest, 0, src, 1, 1);
                self.store(dest, 1, &tag);
            }
            _ => self.project(dest, src, offset),
        }
    }

    fn extract_field(&mut self, h: &str, shift: u32, mask: u64) -> String {
        let bits = self.value(format!("lshr i64 {h}, {shift}"));
        self.value(format!("and i64 {bits}, {mask}"))
    }

    fn move_fields(&mut self, h: &str, fields: [(u32, u32, u64); 3], mut result: String) -> String {
        for (from, to, mask) in fields {
            let shift = if from < to { "shl" } else { "lshr" };
            let bits = self.value(format!("{shift} i64 {h}, {}", from.abs_diff(to)));
            let field = self.value(format!("and i64 {bits}, {}", mask << to));
            result = self.value(format!("or i64 {result}, {field}"));
        }
        result
    }

    fn keep_second(&mut self, h: &str, first: &str) -> String {
        let mask = SECOND
            .fields()
            .into_iter()
            .fold(0, |bits, (_, shift, mask)| bits | (mask << shift));
        let second = self.value(format!("and i64 {h}, {mask}"));
        self.value(format!("or i64 {first}, {second}"))
    }

    pub(super) fn store_test(&mut self, dest: LocalId, test: String) {
        let word = self.value(format!("zext i1 {test} to i64"));
        self.store(dest, 0, &word);
    }

    fn error_is(&mut self, h: &str, error: u64) -> String {
        let tag = self.extract_field(h, ERROR, 0xff);
        self.value(format!("icmp eq i64 {tag}, {error}"))
    }

    fn variant_is(&mut self, h: &str, expected: u64) -> String {
        let tag = self.value(format!("and i64 {h}, {}", VARIANT | (0xff << ERROR)));
        self.value(format!("icmp eq i64 {tag}, {expected}"))
    }

    fn one_of(&mut self, value: &str, tags: impl Iterator<Item = u64>) -> String {
        let mut test = None;
        for tag in tags {
            let equal = self.value(format!("icmp eq i64 {value}, {tag}"));
            test = Some(match test {
                Some(previous) => self.value(format!("or i1 {previous}, {equal}")),
                None => equal,
            });
        }
        test.expect("nonempty match group")
    }

    fn case_test(&mut self, src: LocalId, case: Case) -> String {
        let h = self.load(src, 0);
        match case {
            Case::Ok(None) => self.error_is(&h, 0),
            Case::Ok(Some(b)) => {
                let ok = self.error_is(&h, 0);
                let value = self.load(src, 1);
                let equal = self.value(format!("icmp eq i64 {value}, {}", u8::from(b)));
                self.value(format!("and i1 {ok}, {equal}"))
            }
            Case::OkMember(group) => {
                let ok = self.error_is(&h, 0);
                if matches!(self.ty(src), Ty::Result(ResultShape::Union(all), _) if group == all) {
                    return ok;
                }
                let variant = self.value(format!("and i64 {h}, {VARIANT}"));
                let member = self.one_of(&variant, group.members().map(|s| s as u64));
                self.value(format!("and i1 {ok}, {member}"))
            }
            Case::Wrapped(c) => self.variant_is(&h, header(c.member, c.index + 1)),
            Case::Variant(e, index) => {
                let family = self.variant_is(&h, header(e, 0));
                let value = self.load(src, 1);
                let equal = self.value(format!("icmp eq i64 {value}, {index}"));
                self.value(format!("and i1 {family}, {equal}"))
            }
            Case::Io(io) => {
                let family = self.error_is(&h, u64::from(io.member().tag()));
                let value = self.load(src, 1);
                let cause = self.io_test(&value, io);
                self.value(format!("and i1 {family}, {cause}"))
            }
            Case::Err(group) => {
                let tag = self.extract_field(&h, ERROR, 0xff);
                if matches!(self.ty(src), Ty::Result(_, all) if group == all) {
                    return self.value(format!("icmp ne i64 {tag}, 0"));
                }
                let incomplete = group.contains(Errors::UTF8).then_some(UTF8_INCOMPLETE);
                self.one_of(
                    &tag,
                    group.iter().map(|e| u64::from(e.tag())).chain(incomplete),
                )
            }
        }
    }

    fn io_test(&mut self, value: &str, io: IoVariant) -> String {
        use crate::adr_0069_compilation_targets::{Backend, current};
        let native = matches!(current().backend, Backend::Darwin | Backend::Linux(_));
        let denied = native.then_some(1); // EPERM also means permission denied.
        match io.1 {
            Failure::Read(ErrorKind::Other) => {
                let known = IoVariant::ALL
                    .into_iter()
                    .filter(|v| v.member() == Errors::READ && *v != io)
                    .map(|v| io_number(v.1))
                    .chain(denied);
                let matched = self.one_of(value, known);
                self.value(format!("xor i1 {matched}, true"))
            }
            Failure::Read(ErrorKind::PermissionDenied)
            | Failure::Write(ErrorKind::PermissionDenied) => {
                self.one_of(value, std::iter::once(io_number(io.1)).chain(denied))
            }
            _ => self.value(format!("icmp eq i64 {value}, {}", io_number(io.1))),
        }
    }
}
