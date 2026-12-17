//! Build in a private workspace. Never feed an inspectable copy back to Cargo.
mod admission;
mod units;

use super::{
    Allocator, Graph, NativeEntropy, Root, Selection,
    metadata::{Libraries, Metadata},
    workspace::{Tools, Workspace},
};
use crate::{
    adr_0069_compilation_targets::{self as targets, Backend},
    adr_0092_binding_generation::{
        Bindings, ByteInput, Document, Mode, Native, Output, Passing, Payload, Signature,
        Specialization, Visitor,
    },
    ownership::Access,
};
use std::{collections::BTreeMap, fmt::Write, fs, path::PathBuf};

const CHANNEL: &str = "nightly-2026-11-25";

pub struct Archive {
    pub path: PathBuf,
    pub native_std: bool,
}

pub struct Bridge {
    workspace: Workspace,
    pub archive: Archive,
    pub native_entropy: bool,
    pub report: String,
}

struct Build<'a> {
    tools: Tools,
    workspace: &'a Workspace,
    remap: String,
    metadata: Metadata,
    sysroot: units::Sysroot,
    libraries: Libraries,
    allocator: Option<Allocator>,
    native_std: bool,
    entropy_sources: Option<(&'a std::path::Path, &'a str)>,
    target: &'static str,
}

impl Bridge {
    pub fn check(
        g: &Graph,
        root: &Root,
        selection: &Selection,
        bindings: &mut Bindings,
    ) -> Result<Self, String> {
        let target = targets::current();
        if !matches!(target.backend, Backend::Darwin | Backend::Linux(_)) {
            return Err(format!(
                "{}: {} does not admit ambient Rust execution",
                bindings.calls[0].site, target.name
            ));
        }
        let tools = Tools::new(CHANNEL)?;
        admission::check_compiler(&tools)?;
        let workspace = Workspace::new(&g.root)?;
        let selection = &admission::prepare(g, selection, bindings, &workspace)?;
        workspace.write_manifests(&g.root, &selection.requests, Some(selection))?;
        let metadata = workspace.resolve_with(&tools, target.name, true)?;
        let libraries = metadata.libraries(&g.root, &selection.requests, &mut String::new())?;
        if libraries.selected != selection.resolved || workspace.lockfile()? != selection.cargo_lock
        {
            return Err("Rust bridge graph changed after resolution".into());
        }
        let entropy = g.nodes[&root.package].rust.native_entropy.as_ref();
        let entropy_sources = if let Some(NativeEntropy::Graph {
            blake3, sources, ..
        }) = entropy
        {
            metadata.check_entropy_graph(&g.root, selection, &libraries.roots, blake3)?;
            Some((g.root.as_path(), sources.as_deref().unwrap_or_default()))
        } else {
            None
        };
        // rustc includes source paths in crate hashes. Keep the private
        // directory out of symbol identities across identical invocations.
        let path = workspace.path().canonicalize().map_err(|e| e.to_string())?;
        let path = path
            .to_str()
            .filter(|s| !s.contains('\x1f'))
            .ok_or("invalid Rust build path")?;
        let build = Build {
            remap: format!("--remap-path-prefix={path}=/alunan"),
            sysroot: units::Sysroot::load(&tools, target.name)?,
            libraries,
            entropy_sources,
            allocator: g.nodes[&root.package].rust.allocator,
            native_std: g.nodes[&root.package].rust.native_std,
            tools,
            workspace: &workspace,
            metadata,
            target: target.name,
        };
        let (archive, mut report) = build.generate(selection, bindings).map_err(|e| {
            let sites = bindings
                .calls
                .iter()
                .map(|call| {
                    format!(
                        "{} rust::{}::{}",
                        call.site,
                        bindings.dependencies[call.dependency].alias,
                        call.path.join("::")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            format!("{sites}\n{e}")
        })?;
        if let Some(grant) = entropy {
            let [dep] = bindings.dependencies.as_slice() else {
                return Err("rust.native-entropy requires a single Rust dependency".into());
            };
            let (alias, scope) = match grant {
                NativeEntropy::Direct(alias) => {
                    if dep.owner != super::relative(&g.root, &root.package)
                        || dep.alias != *alias
                        || build.libraries.roots.len() != 1
                        || !archive.native_std
                    {
                        return Err(format!(
                            "rust.native-entropy = {alias:?} requires a direct Rust std crate with no Cargo dependencies in the root package"
                        ));
                    }
                    (alias, format!("{alias:?}"))
                }
                NativeEntropy::Graph {
                    graph,
                    blake3,
                    sources,
                } => {
                    let review = sources
                        .as_ref()
                        .map(|hash| format!(", sources = {hash:?}"))
                        .unwrap_or_default();
                    (
                        graph,
                        format!("{{ graph = {graph:?}, blake3 = {blake3:?}{review} }}"),
                    )
                }
            };
            let imports = if target.backend == Backend::Darwin {
                "CCRandomGenerateBytes"
            } else {
                "getrandom and poll"
            };
            writeln!(
                report,
                "Rust native entropy for rust::{alias} via rust.native-entropy = {scope} permits {imports}"
            )
            .unwrap();
        }
        let bridge = Self {
            workspace,
            archive,
            native_entropy: entropy.is_some(),
            report,
        };
        if bridge.archive.native_std {
            bridge
                .check_imports(bindings)
                .map_err(|e| format!("target {}: Rust std bridge: {e}", target.name))?;
        }
        Ok(bridge)
    }

    fn check_imports(&self, bindings: &Bindings) -> Result<(), String> {
        // Force every imported Rust entry into a link without Alunan host
        // adapters. Their own getrandom and poll imports could mask Rust's.
        let mut c = String::from("int main(void) { void (*volatile entry)(void);\n");
        for call in &bindings.calls {
            let symbol = &call.native.as_ref().unwrap().symbol;
            writeln!(c, "extern void {symbol}(void); entry = {symbol};").unwrap();
        }
        c.push_str("return 0; }");
        let exe = self.workspace.path().join("imports");
        crate::adr_0040_compiler_distribution::build(&c, &exe, false, Some(&self.archive))?;
        crate::host::linked::verify(None, &exe, targets::current(), Some(self))
    }
}

impl Build<'_> {
    fn generate(
        &self,
        selection: &Selection,
        bindings: &mut Bindings,
    ) -> Result<(Archive, String), String> {
        let dir = self.workspace.path();
        let manifest = dir.join("Cargo.toml");
        let mut cargo = fs::read_to_string(&manifest).map_err(|e| e.to_string())?;
        // Linux's prebuilt core groups bounds checks with unwinding code.
        // ThinLTO keeps the live panic path and drops unused personality references.
        cargo.push_str("\n[profile.release]\npanic=\"abort\"\nlto=\"thin\"\n");
        fs::write(&manifest, &cargo).map_err(|e| e.to_string())?;
        let mut docs = BTreeMap::new();
        let mut adapters = BTreeMap::new();
        let mut signatures = Vec::with_capacity(bindings.calls.len());
        let mut specializations = std::collections::HashMap::new();
        let mut report = format!(
            "Rust {CHANNEL}, {} release, panic=abort, lto=thin\n",
            self.target
        );
        if bindings.calls.iter().any(|call| call.mode == Mode::Foreign) {
            report.push_str(
                "Foreign calls can use ambient process authority beyond the named host effects.\n",
            );
        }
        for (i, call) in bindings.calls.iter().enumerate() {
            let dep = &bindings.dependencies[call.dependency];
            let lib = &selection.resolved[&dep.owner][&dep.alias];
            let spec = format!("{}@{}", lib.package, lib.version);
            let doc = match docs.entry(dep.instance) {
                std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    self.cargo(Some(&spec))?;
                    let file = dir
                        .join("target")
                        .join(self.target)
                        .join("doc")
                        .join(format!("{}.json", lib.target));
                    let json = fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
                    e.insert(Document::parse(&json, CHANNEL)?)
                }
            };
            let resolved = doc
                .signature(&call.path, call.argument, dep, &mut bindings.owners)
                .map_err(|e| format!("{} {}: {e}", call.site, call.path.join("::")))?;
            let signature = resolved.signature;
            if signature.visitor.is_some() && call.mode != Mode::Reviewed {
                return Err("a Rust callback requires a reviewed synchronous visitor".into());
            }
            if call.mode == Mode::Reviewed
                && (resolved.argument.is_some() || admission::contract(call) != Some(signature))
            {
                return Err("unreviewed Rust signature".into());
            }
            let output = signature.output.rust_type(i);
            let rust_path = call
                .path
                .iter()
                .map(|part| format!("r#{part}"))
                .collect::<Vec<_>>()
                .join("::");
            let source = adapters
                .entry(dep.adapter)
                .or_insert_with(|| String::from("#![no_std]\n"));
            let mut item = format!("alu_{}::{rust_path}", dep.alias);
            let mut suffix = String::new();
            let (generics, lifetime) = match resolved.argument {
                Some(Specialization::Slice(_)) => ("<'a>", "'a "),
                _ => ("", ""),
            };
            let mut entry = i;
            if let Some(arg) = resolved.argument {
                let concrete = match arg {
                    Specialization::Slice(_) => arg.input().rust_type(lifetime),
                    Specialization::Length(n) => n.to_string(),
                };
                suffix = format!("::<{}>", arg.spelling());
                write!(item, "::<{concrete}>").unwrap();
                // rustdoc can see different re-exports under cfg(doc). Check the
                // actual function item types before sharing a native entry.
                let key = (dep.adapter, dep.instance, resolved.item, arg);
                let (first, original) = specializations
                    .entry(key)
                    .or_insert_with(|| (i, item.clone()));
                entry = *first;
                if original != &item {
                    writeln!(
                        source,
                        r#"const _: () = {{
    fn check{generics}() {{
        fn same<F>(_: F, _: F) {{}}
        same({original}, {item});
    }}
}};"#
                    )
                    .unwrap();
                }
            }
            if let Some(visitor) = signature.visitor {
                let reply = match visitor {
                    Visitor::Bool => "bool",
                    Visitor::Result => "Result<bool, u32>",
                };
                writeln!(
                    source,
                    r#"pub fn invoke_{i}(bytes: &[u8], emit: impl FnMut(u32) -> {reply}) -> {output} {{
    {item}(bytes, emit)
}}"#
                )
                .unwrap();
            } else if entry == i {
                let mut params = vec![];
                let mut inputs = vec![];
                let mut args = vec![];
                if let Some(id) = signature.owner_type() {
                    let owner = &bindings.owners[id.0];
                    if selection.requests[&dep.owner][&dep.alias].runtime == super::Runtime::Core {
                        return Err(format!(
                            "{} needs alloc under a core ceiling for Rust ownership",
                            owner.name
                        ));
                    }
                    let path = owner
                        .path
                        .iter()
                        .map(|n| format!("r#{n}"))
                        .collect::<Vec<_>>()
                        .join("::");
                    writeln!(source, "pub type Owned{i} = alu_{}::{path};", dep.alias).unwrap();
                }
                if let Some((_, pass)) = signature.owner {
                    let ty = format!("{}Owned{i}", pass.prefix());
                    params.push(format!("owner: {ty}"));
                    inputs.push(ty);
                    args.push("owner");
                }
                if let Some(bytes) = signature.bytes {
                    let ty = bytes.rust_type(lifetime);
                    params.push(format!("bytes: {ty}"));
                    inputs.push(ty);
                    args.push("bytes");
                }
                let params = params.join(", ");
                let inputs = inputs.join(", ");
                let args = args.join(", ");
                // A named lifetime in a specialization belongs to invoke. All
                // other bindings can check the signature outside its body.
                if generics.is_empty() {
                    writeln!(source, "const _: fn({inputs}) -> {output} = {item};").unwrap();
                    writeln!(
                        source,
                        "pub fn invoke_{i}({params}) -> {output} {{\n    {item}({args})\n}}"
                    )
                    .unwrap();
                } else {
                    writeln!(source, "pub fn invoke_{i}{generics}({params}) -> {output} {{\n    let f: fn({inputs}) -> {output} = {item};\n    f({args})\n}}").unwrap();
                }
            }
            let contract = match call.mode {
                Mode::Foreign => {
                    let mut needs = format!("needs {}, Abort, Stall", dep.effect);
                    if signature.output.owner().is_some() {
                        needs.push_str(", Alloc<rust::system>");
                    }
                    if signature.consumes() {
                        needs.push_str(", Free<rust::system>");
                    }
                    needs
                }
                Mode::Reviewed if signature.visitor.is_some() => {
                    format!(
                        "needs E: NoRaise, reviewed byte-visitor v1 {}, synchronous, same thread, false stops delivery",
                        admission::DIGEST
                    )
                }
                Mode::Reviewed => {
                    format!("reviewed byte-sum v1 {}", admission::DIGEST)
                }
            };
            writeln!(
                report,
                "{} rust::{}::{}{suffix} as {} {contract}",
                call.site,
                dep.alias,
                call.path.join("::"),
                signature.describe(&bindings.owners)
            )
            .unwrap();
            signatures.push((signature, entry, suffix));
        }
        for (i, source) in &adapters {
            fs::write(dir.join(format!("alunan_adapter_{i}/lib.rs")), source)
                .map_err(|e| e.to_string())?;
        }
        // Compile the actual paths, including documentation-only exports, before
        // choosing symbols. Include the compiled crate hashes in their identity.
        let boxes = !bindings.owners.is_empty();
        let evidence = self
            .compile(boxes)
            .map_err(|error| match self.publish(&adapters, "") {
                Ok(path) => format!("{error}\nGenerated Rust sources {}", path.display()),
                Err(e) => format!("{error}\nCannot preserve generated sources: {e}"),
            })?;
        let native_std = !evidence.standard.is_empty();
        let mut root = String::from("#![no_std]\nextern \"C\" { fn abort() -> !; }\n");
        if native_std {
            let paths = evidence
                .standard
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            if !self.native_std {
                return Err(format!(
                    "Rust std requires rust.native-std = true in the root package\n{paths}"
                ));
            }
            writeln!(report, "Rust std runtime, native panic diagnostics and backtraces with ambient process access\n{paths}").unwrap();
            root.push_str("extern crate std;\n");
        } else {
            root.push_str(
                r#"#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! { unsafe { abort() } }
"#,
            );
        }
        if let Some((_, expected)) = self.entropy_sources {
            if !native_std {
                return Err("rust.native-entropy graph requires Rust std".into());
            }
            evidence.check_sources(expected, &mut report)?;
        }
        let fingerprint = &evidence.fingerprint;
        if evidence.allocating.is_empty() && !boxes && !native_std {
            report.push_str("Rust core runtime\n");
        } else {
            let paths = evidence
                .allocating
                .iter()
                .cloned()
                .chain(
                    bindings
                        .owners
                        .iter()
                        .map(|owner| format!("Rust box for {}", owner.name)),
                )
                .collect::<Vec<_>>()
                .join("\n");
            let Some(Allocator::System) = self.allocator else {
                return Err(format!(
                    "Rust alloc requires rust.allocator = \"system\" in the root package\n{paths}"
                ));
            };
            bindings.allocator = self.allocator;
            root.push_str(include_str!("bridge/allocator.rs"));
            report.push_str("Rust alloc runtime, system allocator via posix_memalign and free\n");
            writeln!(
                report,
                "Allocation failure aborts unless Rust handles it\n{paths}"
            )
            .unwrap();
        }
        if boxes {
            root.push_str(
                r#"extern crate alloc;
use alloc::boxed::Box;
use core::ffi::c_void;
fn publish<T: Unpin + 'static>(value: T) -> *mut c_void {
    Box::into_raw(Box::new(value)).cast()
}
"#,
            );
        }
        for (index, (signature, entry, suffix)) in signatures.into_iter().enumerate() {
            if index != entry {
                bindings.calls[index].native = bindings.calls[entry].native.clone();
                continue;
            }
            let call = &mut bindings.calls[index];
            let dep = &bindings.dependencies[call.dependency];
            let adapter = dep.adapter;
            let key = format!(
                "v2 {CHANNEL} {} {fingerprint} {adapter} {index} {} {}{suffix} {:?} {signature:?}",
                self.target,
                dep.alias,
                call.path.join("::"),
                call.mode
            );
            let symbol = format!("alu_rust_{}", blake3::hash(key.as_bytes()).to_hex());
            if let Some(id) = signature.owner_type() {
                let owner = &mut bindings.owners[id.0];
                if owner.release.is_empty() {
                    owner.release = format!("{symbol}_release");
                    writeln!(
                        root,
                        r#"type Owner{0} = alunan_adapter_{adapter}::Owned{index};
#[no_mangle]
pub unsafe extern "C" fn {1}(ptr: *mut c_void) {{
    drop(unsafe {{ Box::from_raw(ptr.cast::<Owner{0}>()) }});
}}"#,
                        id.0, owner.release
                    )
                    .unwrap();
                    writeln!(
                        report,
                        "{}.release() needs {}, Abort, Stall, Free<rust::system>",
                        owner.name, dep.effect
                    )
                    .unwrap();
                }
            }
            write_entry(&mut root, &symbol, signature, adapter, index);
            call.native = Some(Native { signature, symbol });
        }
        fs::write(dir.join("lib.rs"), &root).map_err(|e| e.to_string())?;
        fs::write(
            &manifest,
            cargo.replace("[lib]", "[lib]\ncrate-type=[\"staticlib\"]"),
        )
        .map_err(|e| e.to_string())?;
        let sources = self.publish(&adapters, &root).map_err(|e| e.to_string())?;
        writeln!(report, "Generated Rust sources {}", sources.display()).unwrap();
        let linked = self
            .compile(boxes)
            .map_err(|e| format!("{e}\nGenerated Rust sources {}", sources.display()))?;
        if linked != evidence {
            return Err("Rust target units changed while building the bridge".into());
        }
        let archive = dir
            .join("target")
            .join(self.target)
            .join("release/libalunan_bridge.a");
        if !archive.is_file() {
            return Err(format!("missing Rust archive {}", archive.display()));
        }
        writeln!(
            report,
            "Rust dependency fingerprint {fingerprint}, executable link checks pending"
        )
        .unwrap();
        Ok((
            Archive {
                path: archive,
                native_std,
            },
            report,
        ))
    }

    // Publish only generated text. Cargo never opens this directory.
    fn publish(&self, adapters: &BTreeMap<usize, String>, root: &str) -> std::io::Result<PathBuf> {
        let parent = self.workspace.path().parent().unwrap();
        let mut hash = blake3::Hasher::new();
        hash.update(blake3::hash(root.as_bytes()).as_bytes());
        for (i, source) in adapters {
            hash.update(&i.to_le_bytes());
            hash.update(blake3::hash(source.as_bytes()).as_bytes());
        }
        let path = parent.join(format!("bindings-{}", hash.finalize().to_hex()));
        let tmp = tempfile::tempdir_in(parent)?;
        if !root.is_empty() {
            fs::write(tmp.path().join("lib.rs"), root)?;
        }
        for (i, source) in adapters {
            let dir = tmp.path().join(format!("alunan_adapter_{i}"));
            fs::create_dir(&dir)?;
            fs::write(dir.join("lib.rs"), source)?;
        }
        match fs::rename(tmp.path(), &path) {
            Ok(()) => Ok(path),
            Err(_) if path.is_dir() => Ok(path),
            Err(e) => Err(e),
        }
    }
}

// Byte loans last for one call. Prepare them before taking ownership of
// a box. A Result writes only the selected one of two disjoint slots.
fn write_entry(
    root: &mut String,
    symbol: &str,
    signature: Signature,
    adapter: usize,
    index: usize,
) {
    let mut params = vec![];
    let mut args = vec![];
    let mut prepare = String::new();
    if signature.owner.is_some() {
        params.push("ptr: *mut c_void".to_string());
        args.push("owner");
    }
    match signature.bytes {
        Some(ByteInput::Slice(access)) => {
            let (ptr, empty, from_raw) = match access {
                Access::Shared => ("*const u8", "&[]", "from_raw_parts"),
                Access::Exclusive => ("*mut u8", "&mut []", "from_raw_parts_mut"),
            };
            params.push(format!("data: {ptr}, len: usize"));
            writeln!(prepare, r#"    assert!(len <= isize::MAX as usize);
    let bytes = if len == 0 {{ {empty} }} else {{ unsafe {{ core::slice::{from_raw}(data, len) }} }};"#).unwrap();
            args.push("bytes");
        }
        Some(ByteInput::Array(n)) => {
            params.push("data: *const u8".into());
            if n == 0 {
                prepare.push_str("    let bytes = [];\n");
            } else {
                writeln!(
                    prepare,
                    "    let bytes = unsafe {{ data.cast::<[u8; {n}]>().read() }};"
                )
                .unwrap();
            }
            args.push("bytes");
        }
        None => (),
    }
    if let Some(visitor) = signature.visitor {
        params.push("context: *mut core::ffi::c_void".into());
        match visitor {
            Visitor::Bool => {
                params.push(
                    r#"emit: unsafe extern "C" fn(*mut core::ffi::c_void, u32) -> bool"#.into(),
                );
                args.push("|value| unsafe { emit(context, value) }");
            }
            Visitor::Result => {
                params.push(
                    r#"emit: unsafe extern "C" fn(*mut core::ffi::c_void, u32, *mut u32) -> u8"#
                        .into(),
                );
                args.push(
                    r#"|value| {
        let mut code = 0;
        match unsafe { emit(context, value, &mut code) } {
            0 => Ok(false),
            1 => Ok(true),
            2 => Err(code),
            _ => unsafe { abort() },
        }
    }"#,
                );
            }
        }
    }
    // Resolve every cast through the same Rust type alias as the release.
    if let Some((id, pass)) = signature.owner {
        let cast = format!("ptr.cast::<Owner{}>()", id.0);
        let expression = match pass {
            Passing::Borrow(access) => format!("{}*{cast}", Passing::Borrow(access).prefix()),
            Passing::Consume => format!("*Box::from_raw({cast})"),
        };
        writeln!(prepare, "    let owner = unsafe {{ {expression} }};").unwrap();
    }
    let ret = match signature.output {
        Output::Value(Payload::U32) => " -> u32",
        Output::Value(Payload::Owner(_)) => " -> *mut c_void",
        Output::Value(Payload::Array(_)) => {
            params.push("ok: *mut u8".into());
            ""
        }
        Output::OptionU8 => {
            params.push("out: *mut u8".into());
            " -> u8"
        }
        Output::Result(payload) => {
            let slot = match payload {
                Payload::U32 => "u32",
                Payload::Array(_) => "u8",
                Payload::Owner(_) => "*mut c_void",
            };
            params.push(format!("ok: *mut {slot}, err: *mut u32"));
            " -> u8"
        }
    };
    writeln!(
        root,
        "#[no_mangle]\npub unsafe extern \"C\" fn {symbol}({}){ret} {{",
        params.join(", ")
    )
    .unwrap();
    root.push_str(&prepare);
    let call = format!(
        "alunan_adapter_{adapter}::invoke_{index}({})",
        args.join(", ")
    );
    let store = |payload| match payload {
        Payload::U32 => "unsafe { ok.write(value) };".into(),
        Payload::Owner(id) => format!("unsafe {{ ok.write(publish::<Owner{}>(value)) }};", id.0),
        Payload::Array(0) => "let _ = value;".into(),
        Payload::Array(n) => format!("unsafe {{ ok.cast::<[u8; {n}]>().write(value) }};"),
    };
    match signature.output {
        Output::Value(Payload::U32) => writeln!(root, "    {call}").unwrap(),
        Output::Value(Payload::Owner(id)) => {
            writeln!(root, "    publish::<Owner{}>({call})", id.0).unwrap()
        }
        Output::Value(payload @ Payload::Array(_)) => {
            let store = store(payload);
            writeln!(root, "    let value = {call};\n    {store}").unwrap()
        }
        Output::OptionU8 => writeln!(
            root,
            r#"    match {call} {{
        None => 0,
        Some(value) => {{ unsafe {{ out.write(value) }}; 1 }}
    }}"#
        )
        .unwrap(),
        Output::Result(payload) => writeln!(
            root,
            r#"    match {call} {{
        Ok(value) => {{ {} 0 }}
        Err(code) => {{ unsafe {{ err.write(code) }}; 1 }}
    }}"#,
            store(payload)
        )
        .unwrap(),
    }
    root.push_str("}\n");
}
