//! Toolchain review v1. The admitted byte-sum has no dependencies, build
//! inputs or generated files. Compile a private copy of exactly the two
//! reviewed inputs so a later path edit cannot replace the implementation.
use super::{
    super::{Runtime, Source, relative, workspace::run},
    Bindings, Graph, Selection, Tools,
};
use crate::adr_0092_binding_generation::{
    ByteInput, Import, Mode, Output, Payload, Signature, Visitor,
};
use crate::ownership::Access;
use std::{borrow::Cow, collections::BTreeSet, fs};

const COMMIT: &str = "739adecd444342128b4ef32cbbd8352856cb1651";
pub(super) const DIGEST: &str = "6fa62791dece2fbd55e600d33e4a45607882515baa03207af95bcb20d6d51b0e";

pub(super) fn contract(call: &Import) -> Option<Signature> {
    if call.argument.is_some() {
        return None;
    }
    let [item] = call.path.as_slice() else {
        return None;
    };
    let (visitor, output) = match item.as_str() {
        "digest" => (None, Output::Value(Payload::U32)),
        "visit" => (Some(Visitor::Bool), Output::Value(Payload::U32)),
        "try_visit" => (Some(Visitor::Result), Output::Result(Payload::U32)),
        _ => return None,
    };
    Some(Signature {
        visitor,
        owner: None,
        bytes: Some(ByteInput::Slice(Access::Shared)),
        output,
    })
}

pub(super) fn check_compiler(tools: &Tools) -> Result<(), String> {
    let mut rustc = tools.rustc();
    rustc.arg("-vV");
    let version =
        String::from_utf8(run(rustc, "Rust compiler identity")?).map_err(|e| e.to_string())?;
    if !version
        .lines()
        .any(|line| line.strip_prefix("commit-hash: ") == Some(COMMIT))
    {
        return Err(format!("Rust bridge requires rustc commit {COMMIT}"));
    }
    Ok(())
}

pub(super) fn prepare<'a>(
    graph: &Graph,
    selection: &'a Selection,
    bindings: &Bindings,
    workspace: &super::Workspace,
) -> Result<Cow<'a, Selection>, String> {
    let mut snapshot = Cow::Borrowed(selection);
    let mut admitted = BTreeSet::new();
    for call in &bindings.calls {
        if call.mode != Mode::Reviewed {
            continue;
        }
        let edge = &bindings.dependencies[call.dependency];
        let failure = || {
            format!(
                "{}: no matching admission for reviewed Rust import rust::{}::{}",
                call.site,
                edge.alias,
                call.path.join("::")
            )
        };
        if contract(call).is_none() {
            return Err(failure());
        }
        if !admitted.insert(edge.instance) {
            continue;
        }
        let lib = &selection.resolved[&edge.owner][&edge.alias];
        let Source::Local(path) = &lib.source else {
            return Err(failure());
        };
        let dir = graph.root.join(&edge.owner).join(path);
        let manifest = fs::read(dir.join("Cargo.toml")).map_err(|_| failure())?;
        let source = fs::read(dir.join("src/lib.rs")).map_err(|_| failure())?;
        let mut hasher = blake3::Hasher::new();
        for bytes in [
            &manifest[..],
            &source[..],
            include_bytes!("../bridge.rs"),
            include_bytes!("units.rs"),
            include_bytes!("allocator.rs"),
            include_bytes!("visitor.alu"),
            include_bytes!("try_visitor.alu"),
            include_bytes!("../metadata.rs"),
            include_bytes!("../workspace.rs"),
            include_bytes!("../../adr_0092_binding_generation.rs"),
            include_bytes!("../../adr_0092_binding_generation/discovery.rs"),
        ] {
            hasher.update(blake3::hash(bytes).as_bytes());
        }
        if hasher.finalize().to_hex().as_str() != DIGEST
            || lib.package != "byte-sum"
            || lib.version != "0.1.0"
            || lib.target != "byte_sum"
        {
            return Err(failure());
        }
        let copy = workspace.path().join(format!("reviewed/{}", edge.instance));
        fs::create_dir_all(copy.join("src")).map_err(|e| e.to_string())?;
        fs::write(copy.join("Cargo.toml"), manifest).map_err(|e| e.to_string())?;
        fs::write(copy.join("src/lib.rs"), source).map_err(|e| e.to_string())?;
        for dep in bindings
            .dependencies
            .iter()
            .filter(|dep| dep.instance == edge.instance)
        {
            let selection = snapshot.to_mut();
            let owner = &dep.owner;
            let requests = selection.requests.get_mut(owner).ok_or_else(failure)?;
            let request = requests.get_mut(&dep.alias).ok_or_else(failure)?;
            if request.default_features
                || request.runtime != Runtime::Core
                || request.features.iter().map(String::as_str).ne(["digest"])
            {
                return Err(failure());
            }
            let path = relative(
                &graph
                    .root
                    .join(owner)
                    .canonicalize()
                    .map_err(|e| e.to_string())?,
                &copy,
            );
            request.path = Some(path.clone());
            selection
                .resolved
                .get_mut(owner)
                .unwrap()
                .get_mut(&dep.alias)
                .unwrap()
                .source = Source::Local(path);
        }
    }
    Ok(snapshot)
}
