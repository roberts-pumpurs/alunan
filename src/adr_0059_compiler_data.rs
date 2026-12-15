use crate::effects::{Call, Effect, Installation, Provider};
use la_arena::{Arena, Idx};
use std::ops::Range;

pub type Span = Range<usize>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ty {
    Bool,
    Bytes,
    ByteArray,
    U8,
    Usize,
    Unit,
    WriteResult,
    ReportResult,
    ReadResult,
    SearchResult,
}

impl Ty {
    pub fn name(self) -> &'static str {
        match self {
            Self::Bool => "Bool",
            Self::Bytes => "Bytes",
            Self::ByteArray => "[u8]",
            Self::U8 => "u8",
            Self::Usize => "usize",
            Self::Unit => "Unit",
            Self::WriteResult => "Result<Unit, WriteError>",
            Self::ReadResult => "Result<usize, ReadError>",
            Self::SearchResult => "Result<Bool, ReadError | WriteError>",
            Self::ReportResult => "Result<Bool, WriteError>",
        }
    }
}

pub struct Signature {
    pub name: String,
    pub span: Span,
    pub captures: Vec<(String, Ty)>,
    pub params: Vec<(String, Ty)>,
    pub result: Ty,
    pub read_bound: Option<usize>,
    pub needs: Vec<Effect>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Binary {
    Add,
    Sub,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

pub type LocalId = Idx<Local>;
pub struct Local(pub Ty);
pub type BlockId = Idx<Block>;

pub enum Target {
    Function(Call),
    Operation { provider: Provider, slot: usize },
}

pub enum Op {
    Constant(usize),
    Copy(LocalId),
    Len(LocalId),
    Index(LocalId, LocalId),
    Array(u8, usize),
    Store(LocalId, LocalId, LocalId),
    ForgetCounter,
    Not(LocalId),
    Binary(Binary, LocalId, LocalId),
    Call(Target, Vec<LocalId>, Option<LocalId>),
    Slice(LocalId, LocalId, LocalId),
    Read(LocalId),
    CheckRead(LocalId, LocalId),
    Failure(crate::stream::Failure),
    Write(LocalId),
    Ok(LocalId),
}

pub struct Instruction {
    pub dest: LocalId,
    pub op: Op,
    pub span: Span,
}

pub enum Exit {
    Return(Option<LocalId>),
    Jump(BlockId),
    Branch {
        test: LocalId,
        yes: BlockId,
        no: BlockId,
    },
    // The error edge returns the original error to the caller.
    Propagate {
        result: LocalId,
        dest: LocalId,
        success: BlockId,
    },
}

pub struct Block {
    pub instructions: Vec<Instruction>,
    pub exit: Exit,
    pub span: Span,
}

pub struct Body {
    pub installations: Vec<Installation>,
    pub entry: BlockId,
    pub locals: Arena<Local>,
    pub blocks: Arena<Block>,
}
