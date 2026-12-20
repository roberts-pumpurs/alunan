use crate::adr_0031_grant_identity::{FileScope, Parameter};
use crate::effects::{Call, Effect, Installation, Provider};
use crate::{adr_0042_reusable_indices::Conditions, aliases::limits};
use la_arena::{Arena, Idx};
use std::ops::Range;

pub type Span = Range<usize>;
pub type SiteId = Idx<Span>;

// Sites belong to one body. Consecutive operations often come from
// one expression, especially when lowering a match or a question mark.
#[derive(Default)]
pub struct Sites(Arena<Span>);

impl Sites {
    pub fn record(&mut self, span: &Span) -> SiteId {
        self.recent(span, 8)
    }

    fn recent(&mut self, span: &Span, limit: usize) -> SiteId {
        if let Some((id, _)) = self
            .0
            .iter()
            .rev()
            .take(limit)
            .find(|(_, previous)| span == *previous)
        {
            return id;
        }
        self.0.alloc(span.clone())
    }

    pub fn relocate(&mut self, span: &Span) {
        for range in self.0.values_mut() {
            range.clone_from(span);
        }
    }
}

impl std::ops::Index<SiteId> for Sites {
    type Output = Span;
    fn index(&self, site: SiteId) -> &Span {
        &self.0[site]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParameterType {
    Value(usize),
    Copy(usize),
    Slice(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ty {
    RustOwner(crate::adr_0092_binding_generation::OwnerId),
    Enum(crate::aliases::EnumId),
    Union(crate::unions::Scalars),
    Receiver(
        usize,
        Option<crate::adr_0035_library_policies::Record>,
        crate::ownership::Access,
    ),
    SelfRef(crate::adr_0035_library_policies::Record, Option<usize>),
    Fields(crate::adr_0035_library_policies::Record, Option<usize>),
    Record(crate::adr_0035_library_policies::Record),
    Parameter(ParameterType),
    Variable,
    Never,
    Bool,
    Error(Errors),
    BorrowedError(Errors),
    Text,
    Bytes,
    Arguments,
    TextParts,
    Int,
    ByteArray,
    SlicePair,
    ResultPair(crate::recover::ResultPair),
    RecoveryPair(crate::adr_0035_library_policies::Record, Errors),
    FieldRef,
    SelectedField(Scalar, crate::ownership::Access),
    SelectedStorage(View, crate::ownership::Access),
    ResultRef,
    ByteRef(crate::ownership::Access),
    U8,
    U32,
    U64,
    Usize,
    Float,
    I64,
    Unit,
    Optional(OptionItem),
    Result(ResultShape, Errors),
    Arena,
    AppendFile(FileScope),
    OwnedFile(FileScope),
    Capability(usize, Option<usize>),
    AppendDir(FileScope),
    Allocator(usize),
    Buffer(Storage),
    RecordSlice(crate::adr_0035_library_policies::Record),
}

pub use crate::adr_0026_owned_strings::Storage;
pub use crate::adr_0049_typed_raise::InfoExit;
pub use crate::unions::Errors;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OptionItem {
    U8,
    View(View),
}

impl OptionItem {
    pub const NO_BYTE: usize = u8::MAX as usize + 1;

    pub fn from_ty(ty: Ty) -> Option<Self> {
        match ty {
            Ty::U8 => Some(Self::U8),
            Ty::Bytes => Some(Self::View(View::Bytes)),
            Ty::Text => Some(Self::View(View::Text)),
            _ => None,
        }
    }

    pub fn ty(self) -> Ty {
        match self {
            Self::U8 => Ty::U8,
            Self::View(view) => view.ty(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum View {
    Bytes,
    Text,
    Records(crate::adr_0026_owned_strings::SequenceElement),
}

impl View {
    pub fn ty(self) -> Ty {
        match self {
            Self::Bytes => Ty::Bytes,
            Self::Text => Ty::Text,
            Self::Records(element) => Ty::RecordSlice(element.record()),
        }
    }
}

// The retry record supplies the allocator identity for both owners.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecoveryValue {
    Scalar(Scalar),
    Storage(View),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResultShape {
    RustOwner(crate::adr_0092_binding_generation::OwnerId),
    Enum(crate::aliases::EnumId),
    Payload(Errors),
    File(FileScope),
    Recovery(crate::adr_0035_library_policies::Record, RecoveryValue),
    Text,
    Record(crate::adr_0035_library_policies::Record),
    Buffer(Storage),
    Scalar(Scalar),
    Union(crate::unions::Scalars),
    Nested(crate::unions::Scalars, Errors),
    OptionalByte,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scalar {
    Int,
    Unit,
    Bool,
    U8,
    U32,
    U64,
    Usize,
    Float,
    I64,
}

impl ResultShape {
    pub const INT: Self = Self::Scalar(Scalar::Int);
    pub const UNIT: Self = Self::Scalar(Scalar::Unit);
    pub const BOOL: Self = Self::Scalar(Scalar::Bool);
    pub const U8: Self = Self::Scalar(Scalar::U8);
    pub const USIZE: Self = Self::Scalar(Scalar::Usize);

    // A Result can carry the caller's views on its success path. Keep the
    // narrower conversion for cleanup owners and implicit control exits.
    pub fn success(value: Ty) -> Option<Self> {
        match value {
            Ty::Optional(OptionItem::U8) => Some(Self::OptionalByte),
            Ty::Record(r) if !value.owns_resource() => Some(Self::Record(r)),
            _ => Self::from_value(value),
        }
    }

    pub fn from_value(value: Ty) -> Option<Self> {
        Some(match value {
            Ty::Enum(id) => Self::Enum(id),
            Ty::Union(set) => Self::Union(set),
            Ty::Text => Self::Text,
            Ty::Int => Self::INT,
            Ty::Unit => Self::UNIT,
            Ty::Bool => Self::BOOL,
            Ty::U8 => Self::U8,
            Ty::U32 => Self::Scalar(Scalar::U32),
            Ty::U64 => Self::Scalar(Scalar::U64),
            Ty::I64 => Self::Scalar(Scalar::I64),
            Ty::Usize => Self::USIZE,
            Ty::Float => Self::Scalar(Scalar::Float),
            Ty::OwnedFile(policy) => Self::File(policy),
            Ty::Buffer(brand) => Self::Buffer(brand),
            Ty::Record(r) if !r.borrowed && !r.two_brands() => Self::Record(r),
            Ty::Result(shape, e) => Self::Nested(crate::unions::Scalars::from_shape(shape)?, e),
            _ => return None,
        })
    }

    pub fn ty(self) -> Ty {
        match self {
            Self::RustOwner(id) => Ty::RustOwner(id),
            Self::File(p) => Ty::OwnedFile(p),
            Self::Recovery(_, RecoveryValue::Scalar(s)) => s.ty(),
            Self::Recovery(record, RecoveryValue::Storage(view)) => Ty::Buffer(Storage {
                brand: record.single_brand().expect("storage retry handle"),
                view,
            }),
            Self::Text => Ty::Text,
            Self::Buffer(brand) => Ty::Buffer(brand),
            Self::Record(r) => Ty::Record(r),
            Self::OptionalByte => Ty::Optional(OptionItem::U8),
            Self::Nested(s, e) => Ty::Result(s.shape(), e),
            Self::Enum(id) => Ty::Enum(id),
            Self::Payload(member) => Ty::Error(member),
            Self::Union(set) => Ty::Union(set),
            Self::Scalar(s) => s.ty(),
        }
    }
}

impl Scalar {
    pub fn ty(self) -> Ty {
        match self {
            Self::Int => Ty::Int,
            Self::Unit => Ty::Unit,
            Self::Bool => Ty::Bool,
            Self::U8 => Ty::U8,
            Self::U32 => Ty::U32,
            Self::U64 => Ty::U64,
            Self::I64 => Ty::I64,
            Self::Usize => Ty::Usize,
            Self::Float => Ty::Float,
        }
    }
}

impl Ty {
    pub fn literal_element(self) -> Option<Ty> {
        match self {
            Self::TextParts => Some(Self::Text),
            Self::RecordSlice(r) => Some(Self::Record(r)),
            Self::Parameter(ParameterType::Slice(i)) => {
                Some(Self::Parameter(ParameterType::Copy(i)))
            }
            _ => None,
        }
    }

    // A view's length stays fixed. Each BufferView instruction takes
    // a fresh snapshot because the underlying buffer can grow or clear.
    pub fn has_stable_length(self) -> bool {
        matches!(
            self,
            Self::Bytes
                | Self::Text
                | Self::Arguments
                | Self::TextParts
                | Self::RecordSlice(_)
                | Self::Parameter(ParameterType::Slice(_))
                | Self::ByteArray
                | Self::SelectedStorage(_, crate::ownership::Access::Shared)
        )
    }

    pub fn sign_bit(self) -> Option<usize> {
        match self {
            Ty::I64 => Some(1usize << 63),
            Ty::Int => Some(crate::adr_0069_compilation_targets::maximum() / 2 + 1),
            _ => None,
        }
    }

    pub fn signed_value(self, bits: usize) -> Option<i64> {
        let sign = self.sign_bit()?;
        Some((bits ^ sign).wrapping_sub(sign) as i64)
    }

    pub fn is_counter(self) -> bool {
        matches!(self, Self::Usize | Self::U32 | Self::U64)
    }

    pub fn record(self) -> Option<crate::adr_0035_library_policies::Record> {
        match self {
            Self::Record(r)
            | Self::Fields(r, _)
            | Self::SelfRef(r, _)
            | Self::Receiver(_, Some(r), _) => Some(r),
            _ => None,
        }
    }

    pub fn text_result(self) -> bool {
        matches!(self, Self::Result(ResultShape::Text, _))
    }
    pub fn borrowed_view(self) -> bool {
        matches!(
            self,
            Self::Receiver(..)
                | Self::SelectedStorage(..)
                | Self::Fields(..)
                | Self::SelfRef(..)
                | Self::Text
                | Self::Bytes
                | Self::Arguments
                | Self::TextParts
                | Self::RecordSlice(_)
                | Self::Parameter(ParameterType::Slice(_))
                | Self::Optional(OptionItem::View(_))
        ) || self.text_result()
            || matches!(self, Self::Record(record) | Self::Result(ResultShape::Record(record), _) if record.borrowed)
    }
    pub fn file_result(self) -> bool {
        matches!(self, Self::Result(ResultShape::File(_), _))
    }
    pub fn owns_file(self) -> bool {
        matches!(self, Self::OwnedFile(_))
            || self.file_result()
            || matches!(self, Self::Record(r) | Self::Result(ResultShape::Record(r), _) if r.has_files())
    }
    pub fn rust_owner(self) -> Option<crate::adr_0092_binding_generation::OwnerId> {
        match self {
            Self::RustOwner(id) | Self::Result(ResultShape::RustOwner(id), _) => Some(id),
            _ => None,
        }
    }
    pub fn owns_resource(self) -> bool {
        self.holds_buffer() || self.owns_file() || self.rust_owner().is_some()
    }
    pub fn holds_buffer(self) -> bool {
        self.storage().is_some() || self.owned_record().is_some()
    }
    pub fn owned_record(self) -> Option<crate::adr_0035_library_policies::Record> {
        match self {
            Self::Record(r)
            | Self::RecoveryPair(r, _)
            | Self::Result(ResultShape::Record(r) | ResultShape::Recovery(r, _), _)
                if r.has_storage() =>
            {
                Some(r)
            }
            _ => None,
        }
    }
    pub fn recovery(self) -> Option<crate::adr_0035_library_policies::Record> {
        match self {
            Self::RecoveryPair(r, _) | Self::Result(ResultShape::Recovery(r, _), _) => Some(r),
            _ => None,
        }
    }
    pub fn finish_recovery(self) -> bool {
        matches!(self, Self::Result(ResultShape::Recovery(..), e) if e.owns())
    }
    pub fn record_result(self) -> bool {
        matches!(self, Self::Result(ResultShape::Record(_), _))
    }
    pub fn storage(self) -> Option<Storage> {
        match self {
            Self::Buffer(storage) | Self::Result(ResultShape::Buffer(storage), _) => Some(storage),
            Self::Result(ResultShape::Recovery(record, RecoveryValue::Storage(view)), _) => {
                Some(Storage {
                    brand: record.single_brand()?,
                    view,
                })
            }
            _ => None,
        }
    }
    pub fn nested_result(self) -> bool {
        matches!(self, Self::Result(ResultShape::Nested(..), _))
    }
    pub fn buffer_result(self) -> bool {
        matches!(self, Self::Result(..)) && self.storage().is_some()
    }
    pub const READ: Self = Self::Result(ResultShape::USIZE, Errors::READ);
    pub const WRITE: Self = Self::Result(ResultShape::UNIT, Errors::WRITE);
    pub fn name(self, aliases: &crate::aliases::Aliases) -> String {
        self.scoped_name(aliases, &[])
    }
    pub fn scoped_name(
        self,
        aliases: &crate::aliases::Aliases,
        file_parameters: &[Parameter],
    ) -> String {
        match self {
            Self::RustOwner(id) => return aliases.visibility.rust.owners[id.0].name.clone(),
            Self::Fields(r, writes) | Self::SelfRef(r, writes @ Some(_)) => {
                let decl = aliases.records.get(r);
                let fields = decl
                    .fields
                    .iter()
                    .enumerate()
                    .map(|(i, f)| {
                        let mode = if aliases.writes.access(writes, i)
                            == crate::ownership::Access::Exclusive
                        {
                            "mut "
                        } else {
                            ""
                        };
                        format!("&{mode}{}", f.name)
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                return format!("{} only {{ {fields} }}", aliases.records.root_name(r));
            }
            Self::Receiver(_, None, _) => "&M",
            Self::Receiver(_, Some(r), _) | Self::SelfRef(r, None) => {
                return format!("&{}", aliases.records.get(r).name);
            }
            Self::Record(record) => {
                let name = aliases.records.name(record.id);
                if !record.has_files() {
                    return name;
                }
                let args = self
                    .file_scopes()
                    .map(|s| s.name(aliases, file_parameters))
                    .collect::<Vec<_>>()
                    .join(", ");
                return format!("{name}<{args}>");
            }
            Self::SelectedField(scalar, access) => {
                let mode = if access == crate::ownership::Access::Exclusive {
                    "mut "
                } else {
                    ""
                };
                return format!("&{mode}{}", scalar.ty().name(aliases));
            }
            Self::SelectedStorage(view, mode) => {
                let access = if mode == crate::ownership::Access::Exclusive {
                    "mut "
                } else {
                    ""
                };
                return format!("&{access}{}", view.owner_name());
            }
            Self::FieldRef => "field reference",
            Self::ResultRef => "borrowed result",
            Self::Parameter(ParameterType::Value(i) | ParameterType::Copy(i)) => {
                return format!("type parameter {}", i + 1);
            }
            Self::Parameter(ParameterType::Slice(i)) => {
                return format!("&[type parameter {}]", i + 1);
            }
            Self::Variable => "type parameter",
            Self::Never => "Never",
            Self::Bool => "Bool",
            Self::Enum(id) => aliases.enum_decl(id).0,
            Self::Union(set) => {
                return set
                    .members()
                    .map(|s| s.ty().name(aliases))
                    .collect::<Vec<_>>()
                    .join(" | ");
            }
            Self::Error(error) => return error.name(aliases),
            Self::BorrowedError(error) => return format!("&{}", error.name(aliases)),
            Self::Optional(kind) => return format!("Option<{}>", kind.ty().name(aliases)),
            Self::Text => "&str",
            Self::Bytes => "Bytes",
            Self::Arguments => "&[Bytes]",
            Self::TextParts => "&[&str]",
            Self::RecordSlice(r) => return format!("&[{}]", aliases.records.name(r.id)),
            Self::Int => "Int",
            Self::ResultPair(pair) => {
                let [a, b] = pair.types();
                return format!("({}, {})", a.name(aliases), b.name(aliases));
            }
            Self::SlicePair => "(&mut [u8], &mut [u8])",
            Self::ByteArray => "[u8]",
            Self::ByteRef(crate::ownership::Access::Shared) => "&u8",
            Self::ByteRef(crate::ownership::Access::Exclusive) => "&mut u8",
            Self::U8 => "u8",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::I64 => "i64",
            Self::Usize => "usize",
            Self::Float => "Float",
            Self::Unit => "Unit",
            Self::Arena => "Arena",
            Self::Capability(id, policy) => {
                return crate::adr_0035_library_policies::capabilities::name(aliases, id, policy);
            }
            Self::AppendDir(r) => {
                return format!(
                    "&{}Dir<{}>",
                    if r.read_only { "Read" } else { "Append" },
                    r.name(aliases, file_parameters)
                );
            }
            Self::AppendFile(r) | Self::OwnedFile(r) => {
                return format!(
                    "{}File<{}>",
                    if r.read_only { "Read" } else { "Append" },
                    r.name(aliases, file_parameters)
                );
            }
            Self::Allocator(_) => "Allocator",
            Self::Buffer(Storage {
                view: View::Records(element),
                ..
            }) => {
                return format!("Sequence<{}>", aliases.records.name(element.record().id));
            }
            Self::Buffer(storage) => storage.name(),
            Self::RecoveryPair(r, errors) => {
                return format!(
                    "({}, {})",
                    Self::Record(r).name(aliases),
                    errors.name(aliases)
                );
            }
            Self::Result(shape @ ResultShape::Recovery(r, _), errors) if !errors.owns() => {
                return format!(
                    "Result<{}, ({}, {})>",
                    shape.ty().name(aliases),
                    Self::Record(r).name(aliases),
                    errors.name(aliases)
                );
            }
            Self::Result(ok, errors) => {
                return format!(
                    "Result<{}, {}>",
                    ok.ty().scoped_name(aliases, file_parameters),
                    errors.name(aliases)
                );
            }
        }
        .into()
    }
}

#[derive(Clone)]
pub struct Callback {
    // Each callback-local identity comes from an ordinary parameter of
    // the enclosing helper. The service itself is shared across helpers.
    pub brand_inputs: Vec<usize>,
    pub file_inputs: Vec<(usize, usize)>,
    pub span: Span,
    pub position: usize,
    pub name: String,
    pub service: usize,
    pub effects: CallbackEffects,
}

#[derive(Clone)]
pub enum CallbackEffects {
    Pure,
    Open(String),
    NoRaise(Span),
}

impl Callback {
    pub fn open(&self) -> bool {
        matches!(self.effects, CallbackEffects::Open(_))
    }
}

#[derive(Clone)]
pub struct Signature {
    pub receiver_effects: crate::adr_0006_traits_and_effects::ReceiverEffects,
    pub receiver_access: crate::ownership::Access,
    pub forbids: crate::restrictions::Promises,
    pub policy: Option<crate::adr_0035_library_policies::constants::Parameter>,
    pub callbacks: Vec<Callback>,
    pub brands: Vec<String>,
    pub file_parameters: Vec<Parameter>,
    pub name: String,
    pub span: Span,
    pub captures: Vec<(String, Ty)>,
    pub params: Vec<(String, Ty)>,
    pub capture_sites: Vec<Span>,
    pub parameter_sites: Vec<Span>,
    // Positions of consuming parameters and whether each binding is mutable.
    pub owners: std::collections::BTreeMap<usize, bool>,
    pub result: Ty,
    pub from: Vec<crate::adr_0024_permission_aliases::Source>,
    pub predicates: Vec<(usize, crate::aliases::policies::Predicate)>,
    pub result_predicate: Option<crate::aliases::policies::Predicate>,
    pub limits: Vec<limits::Parameter>,
    pub slices: Option<crate::adr_0056_slice_results::Contract>,
    pub result_bound: Option<(Conditions<usize>, limits::Site)>,
    pub needs: Vec<Effect>,
}

impl Signature {
    // Handler parameters precede callbacks in the provider list.
    pub fn callback_offset(&self) -> usize {
        self.needs
            .iter()
            .filter(|e| matches!(e, Effect::User(_)))
            .count()
    }

    pub fn argument_position(&self, index: usize) -> usize {
        self.callbacks
            .iter()
            .fold(index, |pos, cb| pos + usize::from(cb.position <= pos))
    }

    pub fn matches_operation(&self, op: &Self) -> bool {
        self.result == op.result
            && self.slices.as_ref().map(|s| s.bounds()) == op.slices.as_ref().map(|s| s.bounds())
            && self.owners == op.owners
            && self.from == op.from
            && self.predicates == op.predicates
            && self.result_predicate == op.result_predicate
            && self
                .limits
                .iter()
                .map(|p| (p.index, &p.bound))
                .eq(op.limits.iter().map(|p| (p.index, &p.bound)))
            && self.result_bound.as_ref().map(|p| &p.0) == op.result_bound.as_ref().map(|p| &p.0)
            && self
                .params
                .iter()
                .map(|p| p.1)
                .eq(op.params.iter().map(|p| p.1))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Binary {
    Add,
    Sub,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    Div,
    Rem,
    Mul,
}

impl Binary {
    pub fn symbol(self) -> &'static str {
        match self {
            Binary::Add => "+",
            Binary::Sub => "-",
            Binary::Mul => "*",
            Binary::Div => "/",
            Binary::Rem => "%",
            Binary::Lt => "<",
            Binary::Le => "<=",
            Binary::Gt => ">",
            Binary::Ge => ">=",
            Binary::Eq => "==",
            Binary::Ne => "!=",
        }
    }
}

pub use crate::adr_0114_unsigned_bits::{Bits, Conversion};

pub type LocalId = Idx<Local>;
pub struct Local(pub Ty);

/// A proof or loan can describe a single field of an aggregate.
/// None covers a whole local, including opaque call results.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    pub local: LocalId,
    pub field: Option<usize>,
}

impl Place {
    pub fn whole(local: LocalId) -> Self {
        Self { local, field: None }
    }
    pub fn field(local: LocalId, index: usize) -> Self {
        Self {
            local,
            field: Some(index),
        }
    }
}
pub type BlockId = Idx<Block>;

#[derive(PartialEq, Eq, Hash)]
pub enum Target {
    Abstract(String),
    Function(Call),
    Tail(usize),
    Operation {
        service: usize,
        provider: Provider,
        slot: usize,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum ByteIndex {
    First,
    At(LocalId),
}

impl Target {
    pub fn signature<'a>(
        &self,
        functions: &'a [Signature],
        services: &'a [crate::effects::Service],
    ) -> Option<&'a Signature> {
        match self {
            Self::Function(call) => Some(&functions[call.function]),
            Self::Tail(index) => Some(&functions[*index]),
            Self::Operation { service, slot, .. } => Some(&services[*service].operations[*slot]),
            Self::Abstract(_) => None,
        }
    }
}

#[derive(PartialEq, Eq, Hash)]
pub enum PredicateSite {
    Value,
    Return,
}

#[derive(PartialEq, Eq, Hash)]
pub enum PathCheck {
    // Both operations are file opens even before the policy is concrete.
    Raw(Option<(usize, std::sync::Arc<[u8]>)>),
    Checked(Option<(usize, std::sync::Arc<[u8]>)>),
    Proven,
}

#[derive(PartialEq, Eq, Hash)]
pub struct LoopCounter {
    pub before: LocalId,
    pub after: LocalId,
    pub increasing: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineOutput {
    Stdout,
    Stderr,
}

#[derive(PartialEq, Eq, Hash)]
pub enum Op {
    Rust(crate::adr_0092_binding_generation::Operation, Vec<LocalId>),
    Abort,
    Constant(usize),
    Comptime(usize, Vec<crate::comptime::Input>),
    Bytes(std::sync::Arc<[u8]>),
    Copy(LocalId),
    Take(LocalId),
    BorrowPlace(LocalId),
    LendFields(LocalId, Vec<usize>),
    StoreField(LocalId, usize, LocalId),
    ForgetField(LocalId, usize),
    Inject(LocalId, Scalar),
    IsMember(LocalId, crate::unions::Scalars),
    IsCase(LocalId, crate::patterns::Case),
    Payload(LocalId),
    ReadSuccess(LocalId),
    PanicCode(LocalId),
    SetInfoExit(LocalId, InfoExit),
    IsInfoExit(LocalId, InfoExit),
    NoView,
    IsSome(LocalId),
    SliceText(LocalId, LocalId, LocalId),
    FindText(LocalId, LocalId),
    MatchesPath(LocalId, LocalId),
    Utf8(LocalId),
    Utf8Offset(LocalId),
    Utf8Incomplete(LocalId),
    Len(LocalId),
    Index(LocalId, LocalId),
    ByteRef(LocalId, ByteIndex),
    FieldAddress(LocalId, usize),
    LoadRef(LocalId),
    StoreRef(LocalId, LocalId),
    CheckedAdd(LocalId, LocalId),
    WrappingAdd(LocalId, LocalId),
    Bits(Bits, LocalId, LocalId),
    Convert(Conversion, LocalId),
    GetByte(LocalId, LocalId),
    Array(crate::moves::ArrayInit, usize),
    SliceLiteral(Vec<LocalId>),
    Concat(LocalId, LocalId),
    FixedArena(usize),
    OpenArena(LocalId),
    EndAllocator(usize),
    EndGrant(usize),
    Reset(LocalId),
    EmptyBuffer,
    MoveBuffer(LocalId),
    CheckLive(LocalId),
    ReserveRelease(LocalId),
    CheckCallbackExit(Vec<LocalId>),
    CheckEscape(LocalId, LocalId),
    BufferView(LocalId),
    Clear(Place),
    Swap([Place; 2]),
    Append {
        buffer: Place,
        bytes: LocalId,
        allocator: Option<LocalId>,
    },
    Free {
        buffer: LocalId,
        allocator: LocalId,
    },
    Store(LocalId, LocalId, LocalId),
    ForgetCounter,
    Not(LocalId),
    Binary(Binary, LocalId, LocalId),
    FloatBinary(Binary, LocalId, LocalId),
    Call(Target, Vec<LocalId>, Option<Conditions<LocalId>>),
    Slice(LocalId, LocalId, LocalId),
    Record(Vec<LocalId>),
    Field(LocalId, usize),
    FieldView(LocalId, usize),
    Pair([LocalId; 2]),
    Part(LocalId, usize),
    Read(LocalId),
    CheckRead(LocalId, Conditions<LocalId>),
    SnapshotLimit(LocalId),
    BoundLiteral(usize),
    // A forwarded slice length is arbitrary within the callee's promises.
    BoundLength,
    BoundCall(usize, Vec<LocalId>, Option<usize>),
    AssumeLimit(LocalId, Conditions<LocalId>),
    CheckLimit(LocalId, Conditions<LocalId>),
    CheckDecrease(Vec<(LocalId, LocalId)>),
    CheckProgress(Vec<LoopCounter>),
    CheckPredicate(LocalId, usize, PredicateSite),
    EnumError(LocalId, Errors),
    ScalarError(LocalId, crate::recover::Constructor),
    WrapError(LocalId, crate::recover::Constructor),
    Recovery([LocalId; 2]),
    PairError([LocalId; 2], crate::recover::Constructor),
    UnwrapError(LocalId, usize),
    Failure(crate::stream::Failure),
    Write(LineOutput, LocalId),
    LendFile(LocalId),
    FileAppend(LocalId, LocalId),
    FileAppendSome(LocalId, LocalId),
    SyncFile(LocalId, crate::stream::Failure),
    FileRead(LocalId, Option<LocalId>, LocalId),
    OpenFile {
        dir: LocalId,
        path: LocalId,
        pattern: PathCheck,
        denied: crate::stream::Failure,
    },
    CloseFile(LocalId, crate::stream::Failure),
    Ok(LocalId),
}

pub struct Instruction {
    pub dest: LocalId,
    pub op: Op,
    pub site: SiteId,
}

#[derive(PartialEq, Eq, Hash)]
pub enum Exit {
    Diverge,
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
        failure: BlockId,
    },
}

impl Exit {
    pub fn successors(&self) -> impl Iterator<Item = BlockId> {
        match *self {
            Self::Jump(next) => [Some(next), None],
            Self::Return(_) | Self::Diverge => [None, None],
            Self::Branch { yes, no, .. } => [Some(yes), Some(no)],
            Self::Propagate {
                success, failure, ..
            } => [Some(success), Some(failure)],
        }
        .into_iter()
        .flatten()
    }
}

pub struct Block {
    pub instructions: Vec<Instruction>,
    pub exit: Exit,
    pub site: SiteId,
}

pub struct Body {
    pub sites: Sites,
    // The operation points to its defer. Each lowered copy has its own exit.
    pub cleanup_exits: Vec<(LocalId, SiteId)>,
    pub held: crate::adr_0023_mixed_field_borrows::Held,
    pub binding_sites: la_arena::ArenaMap<LocalId, Span>,
    pub directory_sites: la_arena::ArenaMap<LocalId, Span>,
    pub limit_sites: la_arena::ArenaMap<LocalId, limits::Site>,
    // Each exclusive byte view keeps its immediate parent for reborrows.
    pub slice_parents: la_arena::ArenaMap<LocalId, LocalId>,
    // Distinguish Ok bindings from errors in move diagnostics. Both use Ty::Error.
    pub success_enums: std::collections::BTreeSet<LocalId>,
    // An event loop with a live owner needs a feasible path to cleanup.
    pub event_loops: la_arena::ArenaMap<BlockId, crate::adr_0046_never::EventLoop>,
    // A borrowed Ok(buffer) points into its Result for the entire arm.
    pub borrowed_buffers: la_arena::ArenaMap<LocalId, LocalId>,
    pub installations: Vec<Installation>,
    pub entry: BlockId,
    pub locals: Arena<Local>,
    pub blocks: Arena<Block>,
}

impl Body {
    // A block can execute twice in one invocation only if it lies on a cycle.
    // Include self-loops, but keep snapshots taken after a loop has finished.
    pub fn repeated_blocks(&self) -> std::collections::BTreeSet<BlockId> {
        use petgraph::{algo::kosaraju_scc, graph::DiGraph};
        let mut graph = DiGraph::new();
        let mut nodes = la_arena::ArenaMap::new();
        for (id, _) in self.blocks.iter() {
            nodes.insert(id, graph.add_node(id));
        }
        for (id, block) in self.blocks.iter() {
            for next in block.exit.successors() {
                graph.add_edge(nodes[id], nodes[next], ());
            }
        }
        kosaraju_scc(&graph)
            .into_iter()
            .filter(|group| group.len() > 1 || graph.contains_edge(group[0], group[0]))
            .flatten()
            .map(|node| graph[node])
            .collect()
    }

    pub fn callees(&self) -> impl Iterator<Item = (usize, &Span)> {
        self.callees_with_installations(|_| true)
    }

    pub fn callees_with_installations(
        &self,
        include: impl Fn(usize) -> bool,
    ) -> impl Iterator<Item = (usize, &Span)> {
        let calls = self
            .blocks
            .values()
            .flat_map(|b| &b.instructions)
            .filter_map(|inst| {
                let callee = match &inst.op {
                    Op::Call(Target::Function(call), ..) => call.function,
                    Op::Call(Target::Tail(index), ..) | Op::Comptime(index, _) => *index,
                    _ => return None,
                };
                Some((callee, &self.sites[inst.site]))
            });
        // An installed handler can call back into the installer through a helper.
        let methods = self
            .installations
            .iter()
            .enumerate()
            .filter(move |(slot, _)| include(*slot))
            .flat_map(|(_, h)| h.methods.iter().map(|method| (method.function, &h.span)));
        calls.chain(methods)
    }

    pub fn array_owner(&self, mut id: LocalId) -> LocalId {
        while let Some(&parent) = self.slice_parents.get(id) {
            id = parent;
        }
        id
    }

    pub fn storage(&self, id: LocalId) -> LocalId {
        self.borrowed_buffers.get(id).copied().unwrap_or(id)
    }

    pub fn sequence_owner(&self, id: LocalId) -> Option<LocalId> {
        matches!(self.locals[id].0.storage()?.view, View::Records(_)).then(|| self.storage(id))
    }
}

#[cfg(test)]
mod sites;
