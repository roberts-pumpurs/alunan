use crate::{
    data::{Errors, ResultShape, Span, Ty},
    diagnostic::{Error, Result},
};

// Values carried by a pair of completed operations or by FinishError.Cleanup.
// A fieldless enum retains its declaration identity even when it fits in a byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompletedValue {
    Scalars(crate::unions::Scalars),
    Enum(crate::aliases::EnumId),
}

impl CompletedValue {
    pub fn from_shape(shape: ResultShape) -> Option<Self> {
        match shape {
            ResultShape::Enum(id) => Some(Self::Enum(id)),
            _ => crate::unions::Scalars::from_shape(shape).map(Self::Scalars),
        }
    }

    pub fn shape(self) -> ResultShape {
        match self {
            Self::Scalars(set) => set.shape(),
            Self::Enum(id) => ResultShape::Enum(id),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResultPair {
    successes: [CompletedValue; 2],
    errors: [crate::data::Errors; 2],
}

impl ResultPair {
    pub fn new(parts: [Ty; 2], site: &Span) -> Result<Self> {
        let [Some((a, left)), Some((b, right))] = parts.map(|part| {
            let Ty::Result(shape, errors) = part else {
                return None;
            };
            Some((CompletedValue::from_shape(shape)?, errors))
        }) else {
            return Err(Error::new(
                site.clone(),
                "expected two Results with scalar, scalar union or fieldless enum success values",
            ));
        };
        Ok(Self {
            successes: [a, b],
            errors: [left, right],
        })
    }

    pub fn types(self) -> [Ty; 2] {
        std::array::from_fn(|i| Ty::Result(self.successes[i].shape(), self.errors[i]))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CleanupOwner {
    File { granted: bool },
    Buffer(crate::data::View),
    Record(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Field {
    Value(CompletedValue),
    Record(crate::adr_0035_library_policies::Record),
    Owner(CleanupOwner),
    Error(Errors),
}

impl Field {
    pub fn name(self, aliases: &crate::aliases::Aliases) -> String {
        match self {
            Self::Value(set) => set.shape().ty().name(aliases),
            Self::Record(record) => Ty::Record(record).name(aliases),
            Self::Owner(CleanupOwner::Buffer(view)) => view.owner_name().to_owned(),
            Self::Owner(CleanupOwner::Record(id)) => aliases.records.name(id),
            Self::Owner(CleanupOwner::File { .. }) => "AppendFile".to_owned(),
            Self::Error(e) => e.name(aliases),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Payload {
    pub first: Field,
    pub second: Option<Errors>,
}

impl Payload {
    pub fn field(self, index: usize) -> Field {
        if index == 0 {
            self.first
        } else {
            Field::Error(self.second.unwrap())
        }
    }

    pub fn arity(self) -> usize {
        if self.second.is_some() { 2 } else { 1 }
    }

    pub fn name(self, aliases: &crate::aliases::Aliases) -> String {
        let first = self.first.name(aliases);
        match self.second {
            None => first,
            Some(second) => format!("({first}, {})", second.name(aliases)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Constructor {
    pub member: crate::data::Errors,
    pub index: usize,
    pub payload: Payload,
}

impl Constructor {
    pub fn resolve(
        aliases: &crate::aliases::Aliases,
        family: &str,
        variant: &str,
        span: &Span,
        expected: Option<Errors>,
    ) -> Result<Self> {
        let (member, index) = if family == "FinishError" {
            let allowed = expected.ok_or_else(|| {
                Error::new(span.clone(), "name a concrete FinishError type alias here")
            })?;
            let member = aliases.finish.select(allowed, span)?;
            let index = aliases
                .finish
                .enums()
                .find(|(e, _, _)| *e == member)
                .and_then(|(_, _, cases)| cases.iter().position(|v| v == variant))
                .ok_or_else(|| {
                    Error::new(
                        span.clone(),
                        format!("unknown variant FinishError.{variant}"),
                    )
                })?;
            (member, index)
        } else {
            aliases.variant(family, variant, span)?
        };
        let payload = aliases.payload(member, index).ok_or_else(|| {
            Error::new(
                span.clone(),
                format!("{family}.{variant} does not take a payload"),
            )
        })?;
        Ok(Self {
            member,
            index,
            payload,
        })
    }

    pub fn name(self, aliases: &crate::aliases::Aliases) -> String {
        let (_, name, variants) = aliases.enums().find(|(e, _, _)| *e == self.member).unwrap();
        format!("{name}.{}", variants[self.index])
    }
}

pub fn success_type(
    aliases: &crate::aliases::Aliases,
    result: Ty,
    boundary: Ty,
    declaration: &Span,
    site: Span,
) -> Result<Ty> {
    let Ty::Result(success, errors) = result else {
        return Err(Error::new(site, "`?` requires a Result value"));
    };
    if result.recovery() != boundary.recovery() {
        return Err(Error::new(
            site,
            "propagation must preserve the cleanup owner and its allocator identity",
        )
        .related(
            declaration.clone(),
            format!("this boundary returns {}", boundary.name(aliases)),
        ));
    }
    if !matches!(boundary, Ty::Result(_, allowed) if allowed.contains(errors)) {
        let errors = match boundary {
            Ty::Result(_, allowed) => errors.except(allowed),
            _ => errors,
        }
        .name(aliases);
        return Err(
            Error::new(site, format!("cannot propagate {errors} here")).related(
                declaration.clone(),
                format!(
                    "this boundary returns {} and cannot return {errors}",
                    boundary.name(aliases)
                ),
            ),
        );
    }
    if errors.owns()
        && result.recovery().is_none()
        && !matches!(boundary, Ty::Result(dest, _) if success == dest)
    {
        if result.owns_file() {
            return Err(Error::new(
                site,
                "cannot propagate a cleanup owner to a different file type, policy or grant",
            )
            .related(
                declaration.clone(),
                "the destination must preserve the opened file's type and scope",
            ));
        }
        return Err(Error::new(
            site,
            "cannot propagate a cleanup owner to a different allocator identity",
        )
        .related(
            declaration.clone(),
            "the destination must preserve the work allocator",
        ));
    }
    Ok(success.ty())
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct IoVariant(&'static str, pub crate::stream::Failure);

impl IoVariant {
    pub const ALL: [Self; 25] = {
        use crate::stream::Failure::*;
        use std::io::ErrorKind::*;
        [
            Self("Failed", Read(Other)),
            Self("LineTooLong", LineTooLong),
            Self("WouldBlock", Read(WouldBlock)),
            Self("Denied", Read(PermissionDenied)),
            Self("Encoding", Read(InvalidData)),
            Self("BindingError", ReadBinding),
            Self("Interrupted", Read(Interrupted)),
            Self("TimedOut", Read(TimedOut)),
            Self("Reset", Read(ConnectionReset)),
            Self("NotConnected", Read(NotConnected)),
            Self("Cancelled", ReadCancelled),
            Self("Closed", WriteClosed),
            Self("BrokenPipe", Write(BrokenPipe)),
            Self("Full", Write(StorageFull)),
            Self("WriteZero", Write(WriteZero)),
            Self("Quota", Write(QuotaExceeded)),
            Self("WouldBlock", Write(WouldBlock)),
            Self("Denied", Write(PermissionDenied)),
            Self("Encoding", Write(InvalidData)),
            Self("Interrupted", Write(Interrupted)),
            Self("TimedOut", Write(TimedOut)),
            Self("Reset", Write(ConnectionReset)),
            Self("NotConnected", Write(NotConnected)),
            Self("Cancelled", WriteCancelled),
            Self("BindingError", WriteBinding),
        ]
    };

    pub fn member(self) -> Errors {
        use crate::stream::Failure;
        match self.1 {
            Failure::Write(_)
            | Failure::WriteCancelled
            | Failure::WriteClosed
            | Failure::WriteBinding => Errors::WRITE,
            _ => Errors::READ,
        }
    }

    pub fn name(self) -> (&'static str, &'static str) {
        (
            if self.member() == Errors::WRITE {
                "WriteError"
            } else {
                "ReadError"
            },
            self.0,
        )
    }

    pub fn named(family: &str, variant: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|v| v.name() == (family, variant))
    }

    pub fn matches(self, error: crate::stream::Failure) -> bool {
        use crate::stream::Failure::Read;
        self.1 == error
            || self.1 == Read(std::io::ErrorKind::Other)
                && matches!(error, Read(_))
                && !Self::ALL.iter().any(|v| v.1 == error)
    }
}

pub fn failure(
    aliases: &crate::aliases::Aliases,
    arg: &crate::syntax::Expr,
    errors: crate::data::Errors,
) -> Result<crate::stream::Failure> {
    use crate::{data::Errors, stream::Failure, syntax::Kind};
    if errors.contains(Errors::PANIC) && matches!(&arg.kind, Kind::Call(n, _) if n == "PanicInfo") {
        return crate::adr_0048_panic_recovery::code(arg).map(Failure::Panic);
    }
    let (family, variant) = match &arg.kind {
        Kind::Member(receiver, variant) => match &receiver.kind {
            Kind::Name(name) => (name.as_str(), variant.as_str()),
            _ => ("", ""),
        },
        Kind::Name(name) => (name.as_str(), ""),
        _ => ("", ""),
    };
    if !variant.is_empty()
        && aliases
            .enums()
            .any(|(member, _, _)| Some(member) == aliases.errors(family))
    {
        let (member, index) = aliases.variant(family, variant, &arg.span)?;
        if let Some(payload) = aliases.payload(member, index) {
            return Err(Error::new(
                arg.span.clone(),
                format!(
                    "{family}.{variant} requires a payload of type {}",
                    payload.name(aliases)
                ),
            ));
        }
        if errors.contains(member) {
            return Ok(Failure::Variant(member, index));
        }
    }
    if let Some(io) = IoVariant::named(family, variant)
        && errors.contains(io.member())
    {
        return Ok(io.1);
    }
    match (family, variant) {
        ("OutOfMemory", "") if errors.contains(Errors::MEMORY) => Ok(Failure::OutOfMemory),
        ("Full", "") if errors.contains(Errors::FULL) => Ok(Failure::Full),
        ("Overflow", "") if errors.contains(Errors::OVERFLOW) => Ok(Failure::Overflow),
        ("BoundsError", "") if errors.contains(Errors::BOUNDS) => Ok(Failure::BoundsError),
        _ => Err(Error::new(
            arg.span.clone(),
            format!("invalid error for {}", errors.name(aliases)),
        )),
    }
}

#[cfg(test)]
mod tests {
    use crate::compiler::compile;
    use std::io;

    const LAUNCH: &str = r#"
enum Launch { Start(usize), Wait, Done }
enum GraphError { Cycle }

fn claim(ready: Bool) -> Result<Launch, GraphError> {
    if ready { return Ok(Launch.Start(42)); }
    Ok(Launch.Wait)
}

fn main() -> Int {
    let Ok(next) = claim(true) else { return 1; };
    match move next {
        Launch.Start(index) => { if index == 42 { return 0; } 2 },
        Launch.Wait => 3,
        Launch.Done => 4,
    }
}
"#;

    const STEP: &str = r#"
struct Issue { id: usize, titleLen: usize, open: Bool, next: usize }
enum Step { Record(Issue), End }
enum DecodeError { Invalid }
type Decoded = Result<Step, DecodeError>;

fn decode(done: Bool) -> Decoded {
    if done { return Ok(Step.End); }
    let issue = Issue { id: 1, titleLen: 2, open: true, next: 4 };
    Ok(Step.Record(move issue))
}

fn forward(result: Decoded) -> Result<Step, DecodeError> {
    let step = (move result)?;
    match move step {
        Step.Record(row) => Ok(Step.Record(move row)),
        Step.End => Ok(Step.End),
    }
}

fn main() -> Int {
    let result = decode(false);
    let active = match &result {
        Ok(step) => match &step { Step.Record(row) => row.open, Step.End => false },
        Err(_) => false,
    };
    let Ok(step) = forward(move result) else { return 1; };
    match move step {
        Step.Record(row) => { if active && row.next == 4 { return 0; } 2 },
        Step.End => 3,
    }
}
"#;

    #[test]
    fn result_payload_enum_carries_a_struct_by_value() {
        compile(STEP).unwrap();
        let via_alias = STEP.replace("Record(Issue)", "Record(Row)");
        compile(&format!("type Row = Issue; {via_alias}")).unwrap();
    }

    #[test]
    fn result_payload_enum_checks_struct_identity_and_moves() {
        for (original, replacement, reason) in [
            (
                "let issue = Issue",
                "let issue = Other",
                "expected Issue, found Other",
            ),
            (
                "Record(move issue)",
                "Record(issue)",
                "use move to transfer a struct",
            ),
            (
                "Record(move issue)",
                "Record(copy issue)",
                "does not implement Copy",
            ),
            (
                "Ok(Step.Record",
                "let taken = move issue; Ok(Step.Record",
                "moved struct",
            ),
            (
                "row.open",
                "{ let taken = move row; true }",
                "cannot move a shared receiver",
            ),
            ("row.open", "&row.open", "borrowed field would outlive"),
            ("Step.End);", "Step.End(1));", "does not take a payload"),
        ] {
            let src = format!(
                "struct Other {{ id: usize, titleLen: usize, open: Bool, next: usize }} {}",
                STEP.replacen(original, replacement, 1)
            );
            let error = compile(&src)
                .err()
                .expect("invalid record payload accepted");
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }

    #[test]
    fn result_payload_enum_survives_let_else_match_and_propagation() {
        compile(LAUNCH).unwrap();
        compile(&format!(
            "{LAUNCH}
            type Claim = Result<Launch, GraphError>;
            fn forward() -> Claim {{
                let next = claim(true)?;
                Ok(move next)
            }}
            fn poll() -> Int {{
                match claim(false) {{
                    Ok(next) => match move next {{
                        Launch.Start(_) => 1, Launch.Wait => 2, Launch.Done => 3,
                    }},
                    Err(GraphError.Cycle) => 4,
                }}
            }}"
        ))
        .unwrap();
    }

    #[test]
    fn result_payload_enum_checks_every_variant_and_match_arm() {
        for (original, replacement, reason) in [
            (
                "Launch.Start(42)",
                "Launch.Unknown(42)",
                "unknown variant Launch.Unknown",
            ),
            ("Launch.Start(42)", "Launch.Start", "requires a payload"),
            ("Launch.Wait)", "Launch.Wait(0))", "does not take a payload"),
            ("Launch.Start(42)", "Launch.Start(true)", "expected usize"),
            (
                "Launch.Start(42)",
                "Other.Start(42)",
                "expected Launch, found Other",
            ),
            (
                "Launch.Wait)",
                "GraphError.Cycle)",
                "expected Launch, found GraphError",
            ),
            ("Launch.Done => 4,", "", "missing match arm for Launch.Done"),
            ("Launch.Start(index)", "Launch.Start", "bind the payload"),
        ] {
            let src = format!(
                "enum Other {{ Start(usize) }} {}",
                LAUNCH.replace(original, replacement)
            );
            let error = compile(&src).err().expect("invalid Launch accepted");
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }

    #[test]
    fn result_payload_enum_rejects_owners_views_and_nested_struct_payloads() {
        for (declaration, reason) in [
            ("struct Row { text: Bytes }", "borrowed views"),
            (
                "struct Row { issue: View } struct View { title: &str }",
                "borrowed views",
            ),
            ("struct Row<A> { data: Buffer<A> }", "allocator identity"),
            ("struct Row<S, G> { file: AppendFile<S, G> }", "file policy"),
            (
                "struct Row { n: usize } enum Outer { Wrap(Step) }",
                "cannot nest Step",
            ),
            (
                "struct Row { n: usize } enum Other { Pair(Row, DecodeError) }",
                "only field",
            ),
        ] {
            let source = format!(
                "type Decoded = Result<Step, DecodeError>;
                 enum Step {{ Record(Row), End }}
                 enum DecodeError {{ Invalid }}
                 {declaration}"
            );
            let error = compile(&source)
                .err()
                .expect("invalid struct payload accepted");
            assert!(
                error.message.contains(reason),
                "{error:?} expected {reason}"
            );
        }
    }

    #[test]
    fn result_payload_enum_with_a_struct_cannot_be_an_error() {
        for use_site in [
            "type Failure = Result<usize, Step>;",
            "type Failure = Result<Result<usize, Step>, DecodeError>;",
            "fn fail() -> Result<usize, Step | DecodeError> { Err(Step.End) }",
            "fn fail() -> Int needs Raise<Step> { Raise.raise(Step.End) }",
        ] {
            let source = format!("{STEP} {use_site}");
            let error = compile(&source).err().expect("used Step as an error");
            assert!(error.message.contains("Step carries a struct"), "{error:?}");
            assert!(error.span.start >= STEP.len(), "{error:?}");
        }
        let error = compile(
            "struct Row { id: usize }
             enum Step { Record(Row), Failed(ReadError) }
             fn map(result: Result<usize, ReadError>) -> Unit {
                 let mapped = (move result).mapErr(Step.Failed);
             }",
        )
        .err()
        .expect("mapped an error to Step");
        assert!(error.message.contains("Step carries a struct"), "{error:?}");
    }

    #[test]
    fn result_payload_enum_rejects_errors_pairs_and_unions() {
        for field in ["GraphError", "usize, GraphError", "usize | Bool"] {
            for declaration in [
                "type Claim = Result<Launch, GraphError>;",
                "fn claim() -> Result<Launch, GraphError> { Ok(Launch.Wait) }",
            ] {
                let src = format!(
                    "enum GraphError {{ Cycle }}
                    enum Launch {{ Wait, Start(usize), Invalid({field}) }}
                    {declaration}"
                );
                let error = compile(&src)
                    .err()
                    .expect("invalid success payload accepted");
                assert!(error.message.contains("one scalar"), "{error:?}");
            }
        }
    }

    #[test]
    fn result_payload_enum_is_move_only() {
        let bare = LAUNCH.replace("match move next", "match next");
        let error = compile(&bare)
            .err()
            .expect("implicitly moved a payload enum");
        assert!(error.message.contains("move next"), "{error:?}");
        for (use_next, reason) in [
            ("let again = next;", "transfer the enum with `move next`"),
            ("let again = copy next;", "cannot copy"),
            ("let again = move next;", "moved enum"),
        ] {
            let src = LAUNCH.replace("match move next", &format!("{use_next} match move next"));
            let error = compile(&src).err().expect("reused a moved enum");
            assert!(error.message.contains(reason), "{error:?}");
        }
    }

    #[test]
    fn result_payload_enum_propagation_still_checks_the_success_path() {
        let src = r#"
            enum Launch { Start(usize), Wait }
            enum GraphError { Cycle }
            fn read(bytes: Bytes) -> Result<u8, GraphError> {
                let result: Result<Launch, GraphError> = Ok(Launch.Start(0));
                let next = (move result)?;
                match move next {
                    Launch.Start(i) => Ok(bytes[i]),
                    Launch.Wait => Err(GraphError.Cycle),
                }
            }"#;
        let error = compile(src).err().expect("unchecked byte access");
        assert!(error.message.contains("byte index"), "{error:?}");
    }

    #[test]
    fn result_payload_enum_preserves_borrows_and_error_moves() {
        let source = r#"
            enum Launch { Start(usize), Wait }
            fn poll(r: Result<Launch, Launch>) -> Int {
                match &r {
                    Ok(next) => match &next { Launch.Start(_) => 1, Launch.Wait => 2 },
                    Err(reason) => match &reason { Launch.Start(_) => 3, Launch.Wait => 4 },
                }
            }"#;
        compile(source).unwrap();
        let borrowed = source.replace("match &next", "match move next");
        let error = compile(&borrowed).err().expect("moved a borrowed enum");
        assert!(error.message.contains("borrowed payload enum"), "{error:?}");
        let implicit = source
            .replace("match &r {", "match move r {")
            .replace("match &reason", "match reason");
        let error = compile(&implicit).err().expect("implicitly moved an error");
        assert!(error.message.contains("move reason"), "{error:?}");
    }

    #[test]
    fn error_positions_require_the_declared_enum_even_with_identical_variants() {
        let source = include_str!("../tests/programs/enum-cause.alu");
        for (original, replacement, diagnostic) in [
            ("Operation | Phase", "Operation", "cannot return Phase"),
            (
                "Lost(Stage)",
                "Lost(Operation)",
                "expected Operation, found Phase",
            ),
            (
                "Stopped(usize, Stage)",
                "Stopped(usize, Operation)",
                "expected Operation, found Phase",
            ),
            (
                "needs Raise<Phase>",
                "needs Raise<Operation>",
                "requires Raise<Phase>",
            ),
        ] {
            let bad = source.replace(original, replacement);
            let error = compile(&bad).err().expect("accepted the wrong enum");
            assert!(error.message.contains(diagnostic), "{error:?}");
        }
    }

    #[test]
    fn result_pairs_preserve_each_error_through_a_move_and_propagation() {
        let source = r#"
            fn both() -> (Result<Unit, WriteError>, Result<Unit, WriteError>) {
                (Err(WriteError.BrokenPipe), Err(WriteError.Full))
            }
            fn report(line: Bytes, pattern: Bytes) -> Result<Bool, WriteError> {
                let (a, b) = both();
                if line.len() > 0 { (move a)?; }
                (move b)?;
                Ok(true)
            }
        "#;
        let p = compile(source).unwrap();
        let reporter = p.reporter("report");
        for (input, failure) in [
            (&b"x"[..], io::ErrorKind::BrokenPipe),
            (b"", io::ErrorKind::StorageFull),
        ] {
            assert_eq!(reporter.report(input, b"", &mut io::sink()), Err(failure));
        }
    }

    #[test]
    fn result_pairs_check_both_types_and_both_moves() {
        let src = include_str!("../tests/programs/try-both.alu");
        let values = include_str!("../tests/programs/pair-values.alu");
        for (bad, message) in [
            (
                src.replace("(move a, move b)", "(move a, move a)"),
                "use of a moved result",
            ),
            (
                src.replace("(move a, move b)", "(a, move b)"),
                "use move to transfer a Result",
            ),
            (src.replace("let (a, b)", "let (a, a)"), "duplicate binding"),
            (
                src.replace(
                    "let a = Output.line(first);",
                    "let a = Output.line(first)?;",
                ),
                "cannot propagate WriteError",
            ),
            (
                values.replace("let (size, last) = move pair", "let (size, last) = pair"),
                "use move to transfer a pair",
            ),
            (
                values.replace("Result<u8, BoundsError>", "Result<usize, Overflow>"),
                "expected Result<usize, Overflow>, found Result<u8, BoundsError>",
            ),
            (
                values.replace("Ok(n) => n == 3", "Ok(n) => b\"abc\"[n] == b'a'"),
                "cannot prove the byte index",
            ),
            (
                values.replace("Result<u8, BoundsError>", "Result<&str, Utf8Error>"),
                "two Results with scalar",
            ),
        ] {
            let err = compile(&bad)
                .err()
                .unwrap_or_else(|| panic!("accepted {bad}"));
            assert!(
                err.message.contains(message),
                "{err:?} expected {message}\n{bad}"
            );
        }
    }

    #[test]
    fn map_err_unwraps_the_original_io_failure_without_retrying() {
        use io::{ErrorKind, Read};
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(ErrorKind::ConnectionReset.into())
            }
        }
        let source = include_str!("../tests/programs/map-err.alu");
        let (prefix, _) = source.split_once("fn main").unwrap();
        let check = format!(
            "{prefix}{}",
            r#"
            fn run(pattern: Bytes) -> Result<Bool, ReadError | WriteError> needs Stdin, Stdout {
                match search() {
                    Ok(_) => Ok(true),
                    Err(SearchError.Read(e)) => Err(move e),
                    Err(SearchError.Write(e)) => Err(move e),
                    Err(SearchError.Decode(_)) => Ok(false),
                }
            }
        "#
        );
        let program = compile(&check).unwrap();
        let mut writes = vec![];
        assert_eq!(
            program.stream(b"x", &mut Broken, &mut writes),
            Some(Err(crate::stream::Failure::Read(
                ErrorKind::ConnectionReset
            )))
        );
        assert!(writes.is_empty());
        assert_eq!(
            program.stream(b"x", &mut &b"hello"[..], &mut &mut [][..]),
            Some(Err(crate::stream::Failure::Write(ErrorKind::WriteZero)))
        );
    }

    #[test]
    fn map_err_rejects_malformed_constructors_and_borrowed_payload_moves() {
        let source = include_str!("../tests/programs/map-err-raise.alu");
        for (code, reason) in [
            (
                source.replace("Alias.Send(Cause.Large)", "RequestError.Send"),
                "requires a payload of type Issue",
            ),
            (
                source.replace(
                    "Alias.Send(Cause.Large)",
                    "RequestError.Stopped(Issue.Large)",
                ),
                "does not take a payload",
            ),
            (
                source.replace(
                    "Alias.Send(Cause.Large)",
                    "RequestError.Send(WriteError.Full)",
                ),
                "invalid error for Issue",
            ),
            (
                source.replace("match relay()", "let p = relay(); match &p"),
                "cannot return a borrowed error",
            ),
            ("enum A { Loop(A) }".into(), "cannot nest A"),
            (
                "enum A { Bad(usize, ReadError | B) } enum B { Offset(usize, ReadError) }".into(),
                "cannot nest B",
            ),
            (
                "enum A { Bad(B) } enum B { Both(ReadError, WriteError) }".into(),
                "first field of a nested payload",
            ),
            (
                "enum A { Bad(B) } enum B { At(C | D) } enum C { X } enum D { X }".into(),
                "first field of a nested payload",
            ),
            (
                "enum A { Bad(B) } enum B { Wrap(C) } enum C { Offset(usize, ReadError) }".into(),
                "cannot nest B",
            ),
        ] {
            let err = compile(&code)
                .err()
                .unwrap_or_else(|| panic!("accepted {code}"));
            assert!(
                err.message.contains(reason),
                "{err:?} expected {reason}\n{code}"
            );
        }
    }
}
