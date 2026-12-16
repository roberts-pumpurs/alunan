//! Cache successful arithmetic and borrow proofs and evaluated scalars. Never load executable code,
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
            crate::adr_0069_compilation_targets::current().name,
            budget,
            inputs,
        )
            .hash(&mut hash);
        self.proof(hash.0.finalize())
    }

    pub fn comptime(&self, address: blake3::Hash, inputs: &[crate::comptime::Input]) -> Proof {
        let mut hash = Digest::default();
        (
            "comptime v1",
            crate::adr_0069_compilation_targets::current().name,
            address,
            inputs,
            crate::comptime::BUDGET,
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
pub(crate) struct Digest(pub(crate) blake3::Hasher);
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
        crate::adr_0069_compilation_targets::current().name,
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
                        // The solver only classifies the argument change.
                        // Cycle checking reads the current destination.
                        Target::Tail(_) => (),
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
        self.transfers(0).is_some()
    }

    // One byte per mutual tail call in graph order. Bind each answer to
    // this proof so corruption cannot turn equality into strict progress.
    pub fn transfers(&self, calls: usize) -> Option<Vec<bool>> {
        self.read(calls)?
            .into_iter()
            .map(|n| match n {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            })
            .collect()
    }

    pub fn scalar(&self) -> Option<usize> {
        Some(usize::from_le_bytes(
            self.read(size_of::<usize>())?.try_into().ok()?,
        ))
    }

    fn read(&self, bytes: usize) -> Option<Vec<u8>> {
        let info = self.path.symlink_metadata().ok()?;
        let size = (self.receipt.len() + bytes) as u64;
        if !info.is_file() || info.len() != size {
            return None;
        }
        let mut data = Vec::new();
        fs::File::open(&self.path)
            .ok()?
            .take(size + 1)
            .read_to_end(&mut data)
            .ok()?;
        if data.len() as u64 != size {
            return None;
        }
        let (digest, value) = data.split_at(self.receipt.len());
        (digest == self.digest(value)).then(|| value.to_vec())
    }

    fn digest(&self, flags: &[u8]) -> [u8; 32] {
        if flags.is_empty() {
            self.receipt
        } else {
            *blake3::keyed_hash(&self.receipt, flags).as_bytes()
        }
    }

    pub fn publish(&self) -> io::Result<()> {
        self.publish_transfers(&[])
    }

    pub fn publish_transfers(&self, forwarding: &[bool]) -> io::Result<()> {
        let flags: Vec<_> = forwarding.iter().copied().map(u8::from).collect();
        self.write(&flags)
    }

    pub fn publish_scalar(&self, value: usize) -> io::Result<()> {
        self.write(&value.to_le_bytes())
    }

    fn write(&self, value: &[u8]) -> io::Result<()> {
        let dir = self.path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(&self.digest(value))?;
        temp.write_all(value)?;
        temp.persist(&self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comptime_ignores_damaged_or_misplaced_answers() {
        let home = tempfile::tempdir().unwrap();
        let cache = Cache(home.path().to_owned());
        let addr = blake3::hash(b"count");
        let entry = cache.comptime(addr, &[]);
        entry.publish_scalar(17).unwrap();
        let mut bytes = fs::read(&entry.path).unwrap();
        let other = cache.comptime(addr, &[crate::comptime::Input::Scalar(1)]);
        fs::write(&other.path, &bytes).unwrap();
        assert_eq!(other.scalar(), None);
        bytes[32] ^= 1;
        fs::write(&entry.path, &bytes).unwrap();
        assert_eq!(entry.scalar(), None);
        fs::write(&entry.path, &bytes[..32]).unwrap();
        assert_eq!(entry.scalar(), None);
    }

    #[test]
    fn mutual_tail_proof_rejects_truncated_or_changed_progress_flags() {
        let home = tempfile::tempdir().unwrap();
        let proof = Cache(home.path().to_owned()).proof(blake3::hash(b"mixed"));
        proof.publish_transfers(&[false, true]).unwrap();
        assert_eq!(proof.transfers(2), Some(vec![false, true]));
        assert!(proof.transfers(1).is_none());
        let mut bytes = fs::read(&proof.path).unwrap();
        *bytes.last_mut().unwrap() = 0;
        fs::write(&proof.path, &bytes).unwrap();
        assert!(proof.transfers(2).is_none());
        fs::write(&proof.path, &bytes[..32]).unwrap();
        assert!(!proof.valid());
    }

    #[test]
    fn disk_cache_separates_checker_versions_and_limits() {
        let p = crate::compiler::compile("fn sum() -> usize { 1 + 1 }").unwrap();
        let body = &p.bodies[0];
        let key = |seconds, version| arithmetic_key(body, Duration::from_secs(seconds), version);
        assert_ne!(key(5, "old"), key(5, "new"));
        assert_ne!(key(5, "old"), key(1, "old"));
    }
}
