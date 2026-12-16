//! Cache successful arithmetic and numeric borrow proofs only. Never load executable code,
//! program graphs, declarations or diagnostic locations from disk.
use crate::data::{Body, Op, Target};
use std::{
    fs,
    hash::{Hash, Hasher},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

pub struct Cache(PathBuf);

impl Cache {
    pub fn for_source(path: &Path) -> Option<Self> {
        let home = std::env::home_dir().filter(|p| p.is_absolute())?;
        let source = fs::canonicalize(path).ok()?;
        let id = blake3::hash(source.as_os_str().as_encoded_bytes());
        let root = if cfg!(target_os = "macos") {
            "Library/Caches"
        } else {
            ".cache"
        };
        Some(Self(
            home.join(root)
                .join("alunan/proofs-v1")
                .join(id.to_hex().as_str()),
        ))
    }

    pub fn arithmetic(&self, body: &Body, budget: Duration) -> Proof {
        self.proof(arithmetic_key(body, budget, env!("ALUNAN_CHECKER")))
    }

    pub fn borrow(&self, inputs: impl Hash, budget: Duration) -> Proof {
        let mut hash = Digest::default();
        (
            "borrow",
            env!("ALUNAN_CHECKER"),
            usize::BITS,
            budget,
            inputs,
        )
            .hash(&mut hash);
        self.proof(hash.0.finalize())
    }

    fn proof(&self, key: blake3::Hash) -> Proof {
        Proof {
            path: self.0.join(key.to_hex().as_str()),
            receipt: blake3::derive_key("alunan proof success v1", key.as_bytes()),
        }
    }
}

#[derive(Default)]
struct Digest(blake3::Hasher);
impl Hasher for Digest {
    fn write(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }
    fn finish(&self) -> u64 {
        u64::from_le_bytes(self.0.finalize().as_bytes()[..8].try_into().unwrap())
    }
}

// Hash precisely the graph that reaches the solver, before proof operations
// are erased. Calls are unknown integers with an optional result bound in
// Op::Call. No declaration index is used to retrieve a saved definition.
// If a proof starts inspecting a callee, include that dependency here.
fn arithmetic_key(body: &Body, budget: Duration, checker: &str) -> blake3::Hash {
    let mut hash = Digest::default();
    (
        "arithmetic",
        checker,
        usize::BITS,
        budget,
        body.locals.len(),
        body.entry,
        body.blocks.len(),
    )
        .hash(&mut hash);
    // ADR 0061 selects bounds by local kind. A scalar projection fits
    // the machine word, while a nested Result can still carry an error.
    for local in body.locals.values() {
        std::mem::discriminant(&local.0).hash(&mut hash);
        local.0.record().map(|r| r.width).hash(&mut hash);
    }
    // ADR 0061 compares calls to the same numeric helper. Number
    // functions on first use in this body, so inserting a declaration
    // cannot invalidate an unrelated proof. Bound and value calls must
    // share one numbering or two different helpers could compare equal.
    let mut functions = std::collections::HashMap::new();
    let mut local_function = |id: usize| {
        let next = functions.len();
        *functions.entry(id).or_insert(next)
    };
    for block in body.blocks.values() {
        block.instructions.len().hash(&mut hash);
        for inst in &block.instructions {
            (inst.dest, std::mem::discriminant(&inst.op)).hash(&mut hash);
            match &inst.op {
                Op::BoundCall(f, args, value) => (local_function(*f), args, value).hash(&mut hash),
                Op::Call(target, args, bound) => {
                    std::mem::discriminant(target).hash(&mut hash);
                    match target {
                        Target::Function(call) => local_function(call.function).hash(&mut hash),
                        other => other.hash(&mut hash),
                    }
                    (args, bound).hash(&mut hash);
                }
                // Byte predicates are checked independently before the
                // solver runs. They add no numeric assumptions.
                Op::CheckPredicate(arg, _, site) => (arg, site).hash(&mut hash),
                other => other.hash(&mut hash),
            }
        }
        block.exit.hash(&mut hash);
    }
    hash.0.finalize()
}

pub struct Proof {
    path: PathBuf,
    receipt: [u8; 32],
}

impl Proof {
    pub fn valid(&self) -> bool {
        let Ok(info) = self.path.symlink_metadata() else {
            return false;
        };
        if !info.is_file() || info.len() != self.receipt.len() as u64 {
            return false;
        }
        let Ok(file) = fs::File::open(&self.path) else {
            return false;
        };
        let mut limited = file.take(33);
        let mut data = Vec::new();
        limited.read_to_end(&mut data).is_ok() && data == self.receipt
    }

    pub fn publish(&self) -> io::Result<()> {
        let dir = self.path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&self.receipt)?;
        temp.persist(&self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_cache_separates_checker_versions_and_limits() {
        let p = crate::compiler::compile("fn sum() -> usize { 1 + 1 }").unwrap();
        let body = &p.bodies[0];
        let key = |seconds, version| arithmetic_key(body, Duration::from_secs(seconds), version);
        assert_ne!(key(5, "old"), key(5, "new"));
        assert_ne!(key(5, "old"), key(1, "old"));
    }
}
