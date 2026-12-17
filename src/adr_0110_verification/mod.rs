//! Required checks on selected packages. Dependencies never contribute proof jobs.
mod project;
mod runner;

use crate::adr_0058_tooling_defaults::Checked;
use crate::adr_0068_packages::{Graph, Resolution, Root, relative};
use crate::adr_0069_compilation_targets as targets;
use crate::adr_0102_lean;
use project::{Project, Tools, key};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap as Map, BTreeSet as Set};
use std::path::{Component, Path, PathBuf};

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Lean,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Job {
    kind: Kind,
    root: String,
    project: PathBuf,
    spec: String,
    proof: String,
}

fn identifier(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

impl Job {
    pub fn validate(&self, bins: &Map<String, PathBuf>, lib: bool) -> Result<(), String> {
        if self.project.as_os_str().is_empty()
            || self
                .project
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err("expected a package-relative verification project".into());
        }
        let (root, item) = self.root.split_once("::").ok_or("expected CRATE::ITEM")?;
        let function = item.rsplit_once("::").map_or(item, |(_, name)| name);
        if !identifier(function) || !(bins.contains_key(root) || root == "lib" && lib) {
            return Err(format!("unknown verification root {}", self.root));
        }
        if root == "lib" && lib && bins.contains_key(root) {
            return Err("ambiguous verification root lib".into());
        }
        for item in [&self.spec, &self.proof] {
            if !item
                .split_once('.')
                .is_some_and(|(m, n)| identifier(m) && identifier(n))
            {
                return Err(format!("expected Module.declaration, found {item:?}"));
            }
        }
        if project::module(&self.spec) == project::module(&self.proof) {
            return Err("specification and proof require separate modules".into());
        }
        Ok(())
    }
    fn subject(&self) -> (&str, &str) {
        self.root.split_once("::").unwrap()
    }
}

#[derive(Deserialize, Serialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    schema: u8,
    job: Job,
    host: String,
    lean: String,
    tools: String,
    semantics: String,
    audit: String,
    inputs: Map<String, String>,
}

impl Pin {
    fn trust(&self, package: &Path, name: &str) -> String {
        key(&[
            b"alunan/verification/1",
            package.as_os_str().as_encoded_bytes(),
            name.as_bytes(),
            &serde_json::to_vec(self).unwrap(),
        ])
    }
}
pub type Locks = Map<PathBuf, Map<String, Pin>>;

#[derive(Clone, Copy, PartialEq)]
pub enum Command<'a> {
    Required,
    Lock,
    Suite,
    Prove(&'a str),
    Explain(&'a str),
    Extract(&'a str),
}

pub struct Plan<'a> {
    jobs: Vec<(&'a Path, &'a str, &'a Job)>,
    packages: Set<&'a Path>,
    command: Command<'a>,
}

impl<'a> Plan<'a> {
    pub fn new(
        graph: &'a Graph,
        roots: &mut Vec<Root>,
        command: Command<'a>,
    ) -> Result<Self, String> {
        let packages: Set<_> = roots
            .iter()
            .map(|r| graph.nodes.get_key_value(&r.package).unwrap().0.as_path())
            .collect();
        if matches!(
            command,
            Command::Prove(_) | Command::Explain(_) | Command::Extract(_)
        ) {
            roots.clear();
        }
        let mut jobs = vec![];
        for &package in &packages {
            let node = &graph.nodes[package];
            for (name, job) in &node.verify {
                if let Command::Prove(n) | Command::Explain(n) | Command::Extract(n) = command
                    && name != n
                {
                    continue;
                }
                let (krate, _) = job.subject();
                let (file, binary) = match node.bins.get(krate) {
                    Some(bin) => (bin, Some(krate.to_owned())),
                    None => (node.lib.as_ref().unwrap(), None),
                };
                if !roots.iter().any(|r| r.file == *file) {
                    roots.push(Root {
                        file: file.clone(),
                        package: package.into(),
                        binary,
                    });
                }
                jobs.push((package, name.as_str(), job));
            }
        }
        match command {
            Command::Prove(n) | Command::Explain(n) | Command::Extract(n) if jobs.len() != 1 => {
                return Err(format!(
                    "expected one claim named {n:?}, found {}. Select a package with -p",
                    jobs.len()
                ));
            }
            Command::Suite if jobs.is_empty() => {
                return Err("no verification jobs in selected packages".into());
            }
            _ => {}
        }
        Ok(Self {
            jobs,
            packages,
            command,
        })
    }

    pub fn locks(&self, graph: &Graph) -> Result<Locks, String> {
        let mut locks: Locks = self
            .packages
            .iter()
            .map(|p| (relative(&graph.root, p), Map::new()))
            .collect();
        if self.jobs.is_empty() {
            return Ok(locks);
        }
        let tools = Tools::load()?;
        for &(package, name, job) in &self.jobs {
            let project = Project::read(package, job)?;
            let pin = project.pin(job, &tools);
            locks
                .get_mut(&relative(&graph.root, package))
                .unwrap()
                .insert(name.into(), pin);
        }
        Ok(locks)
    }
}

#[derive(Serialize)]
#[serde(tag = "outcome", rename_all = "lowercase")]
enum Outcome {
    Established { audit: runner::Audit },
    Open { diagnostic: String },
    Error { diagnostic: String },
}

impl From<Result<runner::Audit, runner::Failure>> for Outcome {
    fn from(result: Result<runner::Audit, runner::Failure>) -> Self {
        match result {
            Ok(audit) => Self::Established { audit },
            Err(runner::Failure::Open(diagnostic)) => Self::Open { diagnostic },
            Err(runner::Failure::Error(diagnostic)) => Self::Error { diagnostic },
        }
    }
}

#[derive(Serialize)]
struct Evidence<'a> {
    version: u8,
    package: &'a str,
    claim: &'a str,
    subject: &'a str,
    subject_digest: String,
    property: &'a str,
    property_digest: String,
    dependencies: &'a Pin,
    target: &'static str,
    evidence: &'static str,
    #[serde(flatten)]
    outcome: Outcome,
    assumptions: Vec<String>,
    bounds: Vec<String>,
    sites: String,
}

impl<'a> Evidence<'a> {
    fn new(
        package: &'a str,
        claim: &'a str,
        pin: &'a Pin,
        subject: adr_0102_lean::Export,
        outcome: Outcome,
    ) -> Self {
        let target = targets::current().name;
        let subject_digest = key(&[
            target.as_bytes(),
            pin.semantics.as_bytes(),
            subject.data.as_bytes(),
        ]);
        let property_digest = key(&[
            pin.job.spec.as_bytes(),
            &serde_json::to_vec(&pin.inputs).unwrap(),
        ]);
        Self {
            version: 1,
            package,
            claim,
            subject: &pin.job.root,
            subject_digest,
            property: &pin.job.spec,
            property_digest,
            dependencies: pin,
            target,
            evidence: "kernel",
            outcome,
            assumptions: vec![],
            bounds: vec![],
            sites: subject.map,
        }
    }

    fn emit(&self, command: Command<'_>, json: bool) -> Result<u8, String> {
        let (code, outcome, error) = match &self.outcome {
            Outcome::Established { .. } => (0, "established", None),
            Outcome::Open { diagnostic } => (1, "open", Some(diagnostic)),
            Outcome::Error { diagnostic } => (2, "error", Some(diagnostic)),
        };
        if json {
            println!(
                "{}",
                serde_json::to_string(self).map_err(|e| e.to_string())?
            );
            return Ok(code);
        }
        if command != Command::Required || error.is_some() {
            eprintln!(
                "{}::{} {outcome} on checked IR {} for {}",
                self.package, self.claim, self.subject, self.target
            );
        }
        if let Some(message) = error {
            eprintln!("{message}");
        }
        if matches!(command, Command::Explain(_)) {
            println!(
                "subject {} {}\nproperty {} {}\nLean {} {}\nNo supplied answers. Native code and host behavior are outside this claim.",
                self.subject,
                self.subject_digest,
                self.property,
                self.property_digest,
                self.dependencies.lean,
                self.dependencies.tools
            );
            if let Outcome::Established { audit } = &self.outcome {
                println!(
                    "{} proves {}\naxioms {}",
                    audit.theorem,
                    audit.statement,
                    audit.axioms.join(", ")
                );
            }
            print!("{}", self.sites);
        }
        Ok(code)
    }
}

fn stale() -> String {
    "verification lock is missing or stale. Review inputs and run `alunan verify lock`".into()
}

#[derive(Default)]
struct Execution<'a> {
    tools: std::cell::OnceCell<Result<Tools, String>>,
    started: Vec<(&'a Path, &'a Pin)>,
}

impl<'a> Execution<'a> {
    fn run(
        &mut self,
        package: &'a Path,
        name: &str,
        pin: &'a Pin,
        subject: &adr_0102_lean::Export,
    ) -> Result<runner::Audit, runner::Failure> {
        use runner::Failure::Error;
        let id = pin.trust(package, name);
        let trust = std::env::var("ALUNAN_VERIFY_TRUST").unwrap_or_default();
        if !trust.split_ascii_whitespace().any(|s| s == id) {
            return Err(Error(format!(
                "untrusted proof {name}. After reviewing the locked project, set ALUNAN_VERIFY_TRUST={id}"
            )));
        }
        let project = Project::read(package, &pin.job).map_err(Error)?;
        let tools = self
            .tools
            .get_or_init(Tools::load)
            .as_ref()
            .map_err(|e| Error(e.clone()))?;
        if project.pin(&pin.job, tools) != *pin {
            return Err(Error(stale()));
        }
        self.started.push((package, pin));
        runner::prove(&pin.job, &project, tools, &subject.render())
    }

    fn recheck(self) -> Result<(), String> {
        if self.started.is_empty() {
            return Ok(());
        }
        let original = self.tools.into_inner().unwrap()?;
        if Tools::load()?.digest != original.digest {
            return Err("verification tools changed during checking".into());
        }
        for (package, pin) in self.started {
            if Project::read(package, &pin.job)?.pin(&pin.job, &original) != *pin {
                return Err(stale());
            }
        }
        Ok(())
    }
}

impl Plan<'_> {
    pub fn execute(
        &self,
        graph: &Graph,
        units: &[Checked],
        resolution: &Resolution,
        json: bool,
    ) -> Result<u8, String> {
        let locks = &resolution.verify;
        if self.command == Command::Lock {
            for &(package, name, _) in &self.jobs {
                let pin = &locks[&relative(&graph.root, package)][name];
                println!(
                    "{} {name} {}",
                    graph.nodes[package].name,
                    pin.trust(package, name)
                );
            }
            return Ok(0);
        }
        if matches!(self.command, Command::Required | Command::Suite) {
            for package in &self.packages {
                if !locks
                    .get(&relative(&graph.root, package))
                    .into_iter()
                    .flat_map(|m| m.keys())
                    .eq(graph.nodes[*package].verify.keys())
                {
                    return Err(stale());
                }
            }
        }
        if self.jobs.is_empty() {
            return Ok(0);
        }
        let lockfile = graph.root.join("alunan.lock");
        let mut execution = Execution::default();
        let mut results = Vec::new();
        for &(package, name, job) in &self.jobs {
            let (krate, item) = job.subject();
            let unit = units
                .iter()
                .find(|u| {
                    u.root.package == package && u.root.binary.as_deref().unwrap_or("lib") == krate
                })
                .ok_or("verification root not checked")?;
            let subject = adr_0102_lean::extract(&unit.program, &unit.sources, item, &[])?;
            if matches!(self.command, Command::Extract(_)) {
                print!("{}", subject.render());
                return Ok(0);
            }
            let pin = locks
                .get(&relative(&graph.root, package))
                .and_then(|m| m.get(name))
                .filter(|pin| pin.job == *job)
                .ok_or_else(stale)?;
            let result = execution.run(package, name, pin, &subject);
            results.push(Evidence::new(
                &graph.nodes[package].name,
                name,
                pin,
                subject,
                result.into(),
            ));
        }
        execution.recheck()?;
        if Graph::discover()? != *graph
            || std::fs::read_to_string(lockfile).map_err(|e| e.to_string())? != resolution.lockfile
            || units.iter().any(|u| !u.sources.package_unchanged())
        {
            return Err("package inputs changed during verification, retry the command".into());
        }
        let mut status = 0;
        for result in results {
            status = status.max(result.emit(self.command, json)?);
        }
        Ok(status)
    }
}
