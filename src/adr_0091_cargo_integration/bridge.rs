//! Build in a private workspace. Never feed an inspectable copy back to Cargo.
mod admission;
mod units;

use super::{
    Allocator, Graph, Root, Selection,
    metadata::{Libraries, Metadata},
    workspace::{Tools, Workspace},
};
use crate::{
    adr_0069_compilation_targets::{self as targets, Backend},
    adr_0092_binding_generation::{
        Bindings, ByteInput, Document, Mode, Native, Output, Payload, Signature,
    },
    ownership::Access,
};
use std::{collections::BTreeMap, fmt::Write, fs, path::PathBuf};

const CHANNEL: &str = "nightly-2026-11-25";

pub struct Bridge {
    _workspace: Workspace,
    pub archive: PathBuf,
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
            allocator: g.nodes[&root.package].rust.allocator,
            tools,
            workspace: &workspace,
            metadata,
            target: target.name,
        };
        let (archive, report) = build.generate(selection, bindings).map_err(|e| {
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
        Ok(Self {
            _workspace: workspace,
            archive,
            report,
        })
    }
}

impl Build<'_> {
    fn generate(
        &self,
        selection: &Selection,
        bindings: &mut Bindings,
    ) -> Result<(PathBuf, String), String> {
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
            let signature = doc
                .signature(&call.path)
                .map_err(|e| format!("{} {}: {e}", call.site, call.path.join("::")))?;
            if call.mode == Mode::Reviewed
                && signature
                    != (Signature {
                        input: ByteInput::Slice(Access::Shared),
                        output: Output::Value(Payload::U32),
                    })
            {
                return Err("unreviewed Rust signature".into());
            }
            signatures.push(signature);
            let input = signature.input.rust_type();
            let output = signature.output.rust_type();
            let rust_path = call
                .path
                .iter()
                .map(|part| format!("r#{part}"))
                .collect::<Vec<_>>()
                .join("::");
            let source = adapters
                .entry(dep.adapter)
                .or_insert_with(|| String::from("#![no_std]\n"));
            writeln!(
                source,
                r#"pub fn invoke_{i}(bytes: {input}) -> {output} {{
    let f: fn({input}) -> {output} = alu_{}::{rust_path};
    f(bytes)
}}"#,
                dep.alias
            )
            .unwrap();
            let contract = match call.mode {
                Mode::Foreign => {
                    format!("needs {}, Abort, Stall", dep.effect)
                }
                Mode::Reviewed => {
                    format!("reviewed byte-sum v1 {}", admission::DIGEST)
                }
            };
            writeln!(
                report,
                "{} rust::{}::{} as {signature} {contract}",
                call.site,
                dep.alias,
                call.path.join("::")
            )
            .unwrap();
        }
        for (i, source) in &adapters {
            fs::write(dir.join(format!("alunan_adapter_{i}/lib.rs")), source)
                .map_err(|e| e.to_string())?;
        }
        // Compile the actual paths, including documentation-only exports, before
        // choosing symbols. Include the compiled crate hashes in their identity.
        let evidence = self
            .compile()
            .map_err(|error| match self.publish(&adapters, "") {
                Ok(path) => format!("{error}\nGenerated Rust sources {}", path.display()),
                Err(e) => format!("{error}\nCannot preserve generated sources: {e}"),
            })?;
        let mut root = String::from(
            r#"#![no_std]
extern "C" { fn abort() -> !; }
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! { unsafe { abort() } }
"#,
        );
        let fingerprint = &evidence.fingerprint;
        if evidence.allocating.is_empty() {
            report.push_str("Rust core runtime\n");
        } else {
            let paths = evidence
                .allocating
                .iter()
                .map(String::as_str)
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
        for (index, (call, signature)) in bindings.calls.iter_mut().zip(signatures).enumerate() {
            let dep = &bindings.dependencies[call.dependency];
            let adapter = dep.adapter;
            let key = format!(
                "v2 {CHANNEL} {} {fingerprint} {adapter} {index} {} {} {:?} {signature:?}",
                self.target,
                dep.alias,
                call.path.join("::"),
                call.mode
            );
            let symbol = format!("alu_rust_{}", blake3::hash(key.as_bytes()).to_hex());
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
            .compile()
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
        Ok((archive, report))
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

// The C caller lends one initialized range for the duration of this call.
// A result has two disjoint output slots. Only the selected slot is written.
fn write_entry(
    root: &mut String,
    symbol: &str,
    signature: Signature,
    adapter: usize,
    index: usize,
) {
    let slot = match signature.output.payload() {
        Payload::U32 => "u32",
        Payload::Array(_) => "u8",
    };
    let tail = match signature.output {
        Output::Value(Payload::U32) => ") -> u32".into(),
        Output::Value(Payload::Array(_)) => ", ok: *mut u8)".into(),
        Output::Result(_) => format!(", ok: *mut {slot}, err: *mut u32) -> u8"),
    };
    match signature.input {
        ByteInput::Slice(access) => {
            let (ptr, empty, from_raw) = match access {
                Access::Shared => ("*const u8", "&[]", "from_raw_parts"),
                Access::Exclusive => ("*mut u8", "&mut []", "from_raw_parts_mut"),
            };
            writeln!(root, r#"#[no_mangle]
pub unsafe extern "C" fn {symbol}(data: {ptr}, len: usize{tail} {{
    if len > isize::MAX as usize {{ unsafe {{ abort() }} }}
    let bytes = if len == 0 {{ {empty} }} else {{ unsafe {{ core::slice::{from_raw}(data, len) }} }};"#).unwrap();
        }
        ByteInput::Array(n) => {
            // Alunan proves the exact byte count at each call. Every byte array has alignment one.
            writeln!(
                root,
                r#"#[no_mangle]
pub unsafe extern "C" fn {symbol}(data: *const u8{tail} {{"#
            )
            .unwrap();
            if n == 0 {
                root.push_str("    let bytes = [];\n");
            } else {
                writeln!(
                    root,
                    "    let bytes = unsafe {{ data.cast::<[u8; {n}]>().read() }};"
                )
                .unwrap();
            }
        }
    }
    let call = format!("alunan_adapter_{adapter}::invoke_{index}(bytes)");
    let store = match signature.output.payload() {
        Payload::U32 => "unsafe { ok.write(value) };".into(),
        // An empty destination need not have a non-null data pointer.
        Payload::Array(0) => "let _ = value;".into(),
        Payload::Array(n) => format!("unsafe {{ ok.cast::<[u8; {n}]>().write(value) }};"),
    };
    match signature.output {
        Output::Value(Payload::U32) => writeln!(root, "    {call}").unwrap(),
        Output::Value(Payload::Array(_)) => {
            writeln!(root, "    let value = {call};\n    {store}").unwrap()
        }
        Output::Result(_) => writeln!(
            root,
            r#"    match {call} {{
        Ok(value) => {{ {store} 0 }}
        Err(code) => {{ unsafe {{ err.write(code) }}; 1 }}
    }}"#
        )
        .unwrap(),
    }
    root.push_str("}\n");
}
