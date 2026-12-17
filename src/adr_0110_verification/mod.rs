//! Required checks on selected packages. Dependencies never contribute proof jobs.
mod evidence;
mod finite;
pub mod obligations;
pub use finite::Level;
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
pub enum Replay {
    Tcp,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Job {
    Lean {
        root: String,
        project: PathBuf,
        spec: String,
        proof: String,
    },
    Veil {
        project: PathBuf,
        model: String,
        check: String,
        spec: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        root: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        replay: Option<Replay>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        progress: Option<String>,
    },
}

fn identifier(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

fn qualified(item: &str) -> Result<(), String> {
    if !item
        .split_once('.')
        .is_some_and(|(m, n)| identifier(m) && identifier(n))
    {
        return Err(format!("expected Module.declaration, found {item:?}"));
    }
    Ok(())
}

impl Job {
    fn entry(&self, unit: &Checked, item: &str) -> Result<usize, String> {
        let index = adr_0102_lean::locate(&unit.program, &unit.sources, item)?;
        if self.tcp() {
            unit.program.validate_tcp(index)?;
        }
        Ok(index)
    }

    fn progress(&self) -> Option<&str> {
        match self {
            Self::Veil { progress, .. } => progress.as_deref(),
            Self::Lean { .. } => None,
        }
    }

    fn tcp(&self) -> bool {
        matches!(
            self,
            Self::Veil {
                replay: Some(Replay::Tcp),
                ..
            }
        )
    }

    pub(crate) fn project(&self) -> &Path {
        match self {
            Self::Lean { project, .. } | Self::Veil { project, .. } => project,
        }
    }

    fn spec(&self) -> &str {
        match self {
            Self::Lean { spec, .. } | Self::Veil { spec, .. } => spec,
        }
    }

    fn root(&self) -> Option<&str> {
        match self {
            Self::Lean { root, .. } => Some(root),
            Self::Veil { root, .. } => root.as_deref(),
        }
    }

    pub fn validate(&self, bins: &Map<String, PathBuf>, lib: bool) -> Result<(), String> {
        if self.project().as_os_str().is_empty()
            || self
                .project()
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err("expected a package-relative verification project".into());
        }
        if let Some(subject) = self.root() {
            let (root, item) = subject.split_once("::").ok_or("expected CRATE::ITEM")?;
            let function = item.rsplit_once("::").map_or(item, |(_, name)| name);
            if !identifier(function) || !(bins.contains_key(root) || root == "lib" && lib) {
                return Err(format!("unknown verification root {subject}"));
            }
            if root == "lib" && lib && bins.contains_key(root) {
                return Err("ambiguous verification root lib".into());
            }
        }
        if self.tcp() && self.root().is_none() {
            return Err("TCP replay requires a root".into());
        }
        if let Some(predicate) = self.progress() {
            qualified(predicate)?;
            if self.tcp() {
                return Err(
                    "temporal cycles require a separate model claim from finite TCP replay".into(),
                );
            }
        }
        qualified(self.spec())?;
        match self {
            Self::Lean { spec, proof, .. } => {
                qualified(proof)?;
                if project::module(spec) == project::module(proof) {
                    return Err("specification and proof require separate modules".into());
                }
            }
            Self::Veil { model, check, .. } if !identifier(model) || !identifier(check) => {
                return Err("expected a model module and named check".into());
            }
            _ => {}
        }
        Ok(())
    }
    fn subject(&self) -> Option<(&str, &str)> {
        self.root().and_then(|s| s.split_once("::"))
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
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    libraries: Map<String, project::Artifact>,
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
    Explore(&'a str),
    Replay(&'a str),
    Graph(&'a str, Level),
    Evidence(&'a str),
}

pub struct Plan<'a> {
    jobs: Vec<(&'a Path, &'a str, &'a Job)>,
    packages: Set<&'a Path>,
    command: Command<'a>,
    replay: Option<finite::Report>,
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
        let replay = if let Command::Replay(file) = command {
            Some(finite::Report::read(file)?)
        } else {
            None
        };
        let focus = match command {
            Command::Prove(name)
            | Command::Extract(name)
            | Command::Explain(name)
            | Command::Evidence(name)
            | Command::Graph(name, _)
            | Command::Explore(name) => Some(name),
            Command::Replay(_) => replay.as_ref().map(|r| r.claim.as_str()),
            _ => None,
        };
        if focus.is_some() {
            roots.clear();
        }
        let mut jobs = vec![];
        for &package in &packages {
            let node = &graph.nodes[package];
            if replay.as_ref().is_some_and(|r| r.package != node.name) {
                continue;
            }
            for (name, job) in &node.verify {
                if focus.is_some_and(|n| name != n) {
                    continue;
                }
                if let Some((krate, _)) = job.subject() {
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
                }
                jobs.push((package, name.as_str(), job));
            }
        }
        if let Some(n) = focus {
            if jobs.len() != 1 {
                return Err(format!(
                    "expected one claim named {n:?}, found {}. Select a package with -p",
                    jobs.len()
                ));
            }
            match (command, jobs[0].2) {
                (Command::Prove(_) | Command::Extract(_), Job::Veil { .. }) => {
                    return Err("select a Lean proof".into());
                }
                (
                    Command::Explore(_) | Command::Replay(_) | Command::Graph(..),
                    Job::Lean { .. },
                ) => {
                    return Err("select a Veil model".into());
                }
                _ => {}
            }
        }
        if command == Command::Suite && jobs.is_empty() {
            return Err("no verification jobs in selected packages".into());
        }
        Ok(Self {
            jobs,
            packages,
            command,
            replay,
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
            pin.job.spec().as_bytes(),
            &serde_json::to_vec(&pin.inputs).unwrap(),
        ]);
        Self {
            version: 1,
            package,
            claim,
            subject: pin.job.root().unwrap(),
            subject_digest,
            property: pin.job.spec(),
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
        if matches!(command, Command::Evidence(_)) {
            self.graph(outcome).emit(self, json)?;
            return Ok(code);
        }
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
    fn run<T>(
        &mut self,
        package: &'a Path,
        name: &str,
        pin: &'a Pin,
        execute: impl FnOnce(&Project, &Tools) -> Result<T, runner::Failure>,
    ) -> Result<T, runner::Failure> {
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
        execute(&project, tools)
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

fn checked_subject<'a>(
    job: &'a Job,
    package: &Path,
    units: &'a [Checked],
) -> Result<Option<(&'a Checked, &'a str)>, String> {
    let Some((krate, item)) = job.subject() else {
        return Ok(None);
    };
    let unit = units
        .iter()
        .find(|u| u.root.package == package && u.root.binary.as_deref().unwrap_or("lib") == krate)
        .ok_or("verification root not checked")?;
    Ok(Some((unit, item)))
}

// Coverage intent has no simulation theorem. Bind it conservatively to the
// checked crate and all its original sources, including the source map.
fn coverage(unit: &Checked) -> String {
    let mut program = unit.program.dump(&unit.sources.text);
    for (path, text, _) in unit.sources.diagnostic_sources() {
        program.push_str(&key(&[
            path.as_os_str().as_encoded_bytes(),
            text.as_bytes(),
        ]));
    }
    program
}

enum Report<'a> {
    Kernel(Box<Evidence<'a>>),
    Model(Box<finite::Report>),
    View(String, u8),
}

impl Plan<'_> {
    // Called after the required checks have matched every project to its pin.
    pub fn checked_inputs<'a>(
        &'a self,
        graph: &'a Graph,
        resolution: &'a Resolution,
    ) -> impl Iterator<Item = PathBuf> + 'a {
        self.jobs.iter().flat_map(move |&(package, name, job)| {
            let dir = package.join(job.project());
            let pin = &resolution.verify[&relative(&graph.root, package)][name];
            pin.inputs.keys().map(move |file| dir.join(file))
        })
    }

    pub fn execute(
        &self,
        graph: &Graph,
        units: &[Checked],
        resolution: &Resolution,
        json: bool,
    ) -> Result<u8, String> {
        let locks = &resolution.verify;
        if self.command == Command::Lock {
            for &(package, name, job) in &self.jobs {
                if let Some((unit, item)) = checked_subject(job, package, units)? {
                    job.entry(unit, item)?;
                }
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
            let checked = checked_subject(job, package, units)?;
            let locked = || {
                locks
                    .get(&relative(&graph.root, package))
                    .and_then(|m| m.get(name))
                    .filter(|pin| pin.job == *job)
                    .ok_or_else(stale)
            };
            let owner = &graph.nodes[package].name;
            match job {
                Job::Lean { spec, proof, .. } => {
                    let (unit, item) = checked.ok_or("missing proof subject")?;
                    let subject = adr_0102_lean::extract(&unit.program, &unit.sources, item, &[])?;
                    if matches!(self.command, Command::Extract(_)) {
                        print!("{}", subject.render());
                        return Ok(0);
                    }
                    let pin = locked()?;
                    let result = execution.run(package, name, pin, |project, tools| {
                        runner::prove(
                            spec,
                            proof,
                            project,
                            tools,
                            &subject.render(),
                            matches!(self.command, Command::Evidence(_)),
                        )
                    });
                    results.push(Report::Kernel(Box::new(Evidence::new(
                        owner,
                        name,
                        pin,
                        subject,
                        result.into(),
                    ))));
                }
                Job::Veil {
                    model, check, spec, ..
                } => {
                    let checked = checked
                        .map(|(unit, item)| job.entry(unit, item).map(|id| (unit, id)))
                        .transpose()?;
                    let program = checked.map(|(unit, _)| coverage(unit)).unwrap_or_default();
                    let pin = locked()?;
                    let mut report = finite::Report::new(owner, name, pin, model, check, &program);
                    let replay = self.replay.as_ref();
                    if replay.is_some_and(|old| !report.matches(old)) {
                        return Err(
                            "stale model trace. Check the program, proof inputs and target".into(),
                        );
                    }
                    match execution.run(package, name, pin, |project, tools| {
                        runner::explore(model, check, spec, job.progress(), project, tools)
                    }) {
                        Ok(graph) => {
                            if let Err(message) = report.check(&graph, replay) {
                                report.failed(message);
                            } else if report.completed()
                                && job.tcp()
                                && matches!(
                                    self.command,
                                    Command::Required
                                        | Command::Suite
                                        | Command::Explain(_)
                                        | Command::Replay(_)
                                )
                            {
                                let (unit, entry) = checked.ok_or("missing TCP replay root")?;
                                report.replay_tcp(&graph, unit, entry);
                            } else if report.completed()
                                && let Command::Graph(_, level) = self.command
                            {
                                results.push(Report::View(
                                    graph.render(&report, level, json)?,
                                    report.status(),
                                ));
                                continue;
                            }
                        }
                        Err(runner::Failure::Error(message) | runner::Failure::Open(message)) => {
                            report.failed(message)
                        }
                    }
                    results.push(Report::Model(Box::new(report)));
                }
            }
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
            let code = match result {
                Report::Kernel(report) => report.emit(self.command, json)?,
                Report::Model(report) if matches!(self.command, Command::Evidence(_)) => {
                    report.graph().emit(&report, json)?;
                    report.status()
                }
                Report::Model(report) => report.emit(self.command, json)?,
                Report::View(text, code) => {
                    println!("{text}");
                    code
                }
            };
            status = status.max(code);
        }
        Ok(status)
    }
}

#[cfg(test)]
mod tests;
