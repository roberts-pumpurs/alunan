use super::project::{self, Project, Tools};
use super::{Map, Set};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Audit {
    pub theorem: String,
    pub statement: String,
    pub axioms: Vec<String>,
    #[serde(skip_serializing)]
    pub declarations: Vec<Declaration>,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Theorem,
    Definition,
    Inductive,
    Constructor,
    Recursor,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Theorem => "theorem",
            Self::Definition => "definition",
            Self::Inductive => "inductive",
            Self::Constructor => "constructor",
            Self::Recursor => "recursor",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Declaration {
    pub name: String,
    pub module: String,
    pub kind: Kind,
    pub statement: String,
    pub signature: Vec<(String, String)>,
    pub body: Vec<(String, String)>,
    pub axioms: Vec<String>,
}

fn allowed(axioms: &[String]) -> bool {
    axioms
        .iter()
        .all(|a| matches!(a.as_str(), "propext" | "Classical.choice" | "Quot.sound"))
}

impl Audit {
    fn complete(&self, spec: &str, modules: &Set<String>) -> bool {
        let local: Map<_, _> = self
            .declarations
            .iter()
            .map(|d| (d.name.as_str(), d))
            .collect();
        if local.len() != self.declarations.len()
            || !local.get(self.theorem.as_str()).is_some_and(|d| {
                d.kind == Kind::Theorem && d.statement == self.statement && d.axioms == self.axioms
            })
        {
            return false;
        }
        let mut seen = Set::new();
        let mut todo = vec![spec, self.theorem.as_str()];
        while let Some(name) = todo.pop() {
            if !seen.insert(name) {
                continue;
            }
            let Some(d) = local.get(name) else {
                return false;
            };
            if !modules.contains(&d.module) || d.statement.is_empty() || !allowed(&d.axioms) {
                return false;
            }
            for (reference, origin) in d.signature.iter().chain(&d.body) {
                match local.get(reference.as_str()) {
                    Some(dep) if dep.module == *origin => todo.push(reference),
                    None if !modules.contains(origin) => (),
                    _ => return false,
                }
            }
        }
        seen.len() == local.len()
    }
}

pub enum Failure {
    Open(String),
    Error(String),
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        Self::Error(e.to_string())
    }
}

struct Run<'a> {
    dir: &'a Path,
    tools: &'a Tools,
    libraries: &'a project::Libraries,
}

impl Run<'_> {
    fn lean(&self, args: &[&str], proof: bool) -> Result<String, Failure> {
        let lean = self.tools.root.join("bin/lean");
        // Project authors are trusted to read local data. Disable reuse because
        // this profile does not enumerate every possible input to a tactic.
        if !cfg!(target_os = "macos") {
            return Err(Failure::Error(
                "no offline Lean runner for this host".into(),
            ));
        }
        let search = |dirs: &[std::path::PathBuf]| {
            std::env::join_paths(std::iter::once(self.dir).chain(dirs.iter().map(|p| p.as_path())))
                .map_err(|e| Failure::Error(e.to_string()))
        };
        let output = Command::new("/usr/bin/sandbox-exec")
            .current_dir(self.dir)
            .env_clear()
            .env("HOME", self.dir)
            .env("LEAN_PATH", search(&self.libraries.modules)?)
            .env("LEAN_SRC_PATH", search(&self.libraries.sources)?)
            .arg("-D")
            .arg(format!("JOB={}", self.dir.display()))
            .args([
                "-p",
                r#"(version 1)
                (allow default)
                (deny network*)
                (deny process-fork)
                (deny file-write*)
                (allow file-write* (subpath (param "JOB")) (literal "/dev/null"))"#,
            ])
            .arg(lean)
            .arg("-j2")
            .args(args)
            .output()?;
        let text = String::from_utf8_lossy(&output.stdout);
        if !output.status.success() {
            let error = format!(
                "Lean {:?} ({})\n{text}{}",
                args,
                output.status,
                String::from_utf8_lossy(&output.stderr)
            );
            return Err(
                if proof && output.status.code() == Some(1) && text.contains("error") {
                    Failure::Open(error)
                } else {
                    Failure::Error(error)
                },
            );
        }
        Ok(text.into_owned())
    }

    fn compile(&self, module: &str, proof: bool) -> Result<(), Failure> {
        let out = format!("{module}.olean");
        self.lean(&["-o", &out, &format!("{module}.lean")], proof)?;
        if !self.dir.join(out).is_file() {
            return Err(Failure::Error(format!("missing compiled module {module}")));
        }
        Ok(())
    }

    fn visit(
        &self,
        name: &str,
        project: &Project,
        done: &mut Set<String>,
        stack: &mut Set<String>,
    ) -> Result<(), Failure> {
        if done.contains(name) {
            return Ok(());
        }
        if !stack.insert(name.to_owned()) {
            return Err(Failure::Error(format!("cycle in proof imports at {name}")));
        }
        let deps = self.lean(&["--src-deps", &format!("{name}.lean")], false)?;
        for path in deps.lines() {
            if let Ok(local) = Path::new(path).strip_prefix(self.dir)
                && let Some(file) = local.to_str()
                && project.files.contains_key(file)
                && let Some(module) = file.strip_suffix(".lean")
            {
                self.visit(module, project, done, stack)?;
            }
        }
        self.compile(name, self.libraries.modules.is_empty())?;
        stack.remove(name);
        done.insert(name.to_owned());
        Ok(())
    }
}

fn prepare<'a>(dir: &'a Path, project: &'a Project, tools: &'a Tools) -> Result<Run<'a>, Failure> {
    let run = Run {
        dir,
        tools,
        libraries: &project.libraries,
    };
    let version = run.lean(&["--githash"], false)?;
    if version.trim() != "611c117bfaf7b7ae1cfcf246ce6fba31e8f509e9" {
        return Err(Failure::Error(format!("wrong Lean revision {version}")));
    }
    for (file, data) in &project.files {
        if file.ends_with(".lean") {
            fs::write(dir.join(file), data)?;
        }
    }
    Ok(run)
}

pub fn explore(
    model: &str,
    check: &str,
    spec: &str,
    progress: Option<&str>,
    project: &Project,
    tools: &Tools,
) -> Result<super::finite::Graph, Failure> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().canonicalize()?;
    let run = prepare(&path, project, tools)?;
    fs::write(path.join("AlunanFinite.lean"), project::FINITE)?;
    run.compile("AlunanFinite", false)?;
    run.visit(model, project, &mut Set::new(), &mut Set::new())?;
    let namespace = project::module(spec);
    let temporal = progress
        .map(|name| format!(" (some (``{name}, {name}))"))
        .unwrap_or_default();
    let driver = format!(
        "import {model}\nimport AlunanFinite\nopen {namespace} Veil Veil.ModelChecker\n#eval AlunanFinite.run {model}.{check} {{ name := ``{spec}, property := fun th s => {spec} th s }}{temporal}\n"
    );
    fs::write(path.join("RunModel.lean"), driver)?;
    let result = path.join("graph.json");
    if result.exists() {
        return Err(Failure::Error("unexpected prior model record".into()));
    }
    run.lean(&["RunModel.lean"], false)?;
    serde_json::from_slice(&fs::read(result)?)
        .map_err(|e| Failure::Error(format!("invalid model record: {e}")))
}

pub fn prove(
    spec_name: &str,
    proof_name: &str,
    project: &Project,
    tools: &Tools,
    graph: &str,
    evidence: bool,
) -> Result<Audit, Failure> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().canonicalize()?;
    let run = prepare(&path, project, tools)?;
    for (name, data) in [
        ("Alunan", project::SEMANTICS),
        ("Subject", graph),
        ("Audit", project::AUDIT),
    ] {
        fs::write(path.join(format!("{name}.lean")), data)?;
        run.compile(name, false)?;
    }
    let spec = project::module(spec_name);
    let proof = project::module(proof_name);
    let mut done = Set::new();
    for module in [spec, proof] {
        run.visit(module, project, &mut done, &mut Set::new())?;
    }
    let modules = if evidence {
        done.iter()
            .map(|name| format!(" {name:?}"))
            .collect::<String>()
    } else {
        String::new()
    };
    let check = format!(
        "import Audit\nimport Subject\nimport {spec}\nimport {proof}\n\nexample : Alunan.V3.Program → Prop := {spec_name}\nexample : {spec_name} Subject.program := {proof_name}\n#record_proof {proof_name} {spec_name}{modules}\n"
    );
    fs::write(path.join("CheckProof.lean"), check)?;
    let result = path.join("audit.json");
    if result.exists() {
        return Err(Failure::Error("unexpected prior proof record".into()));
    }
    run.lean(&["CheckProof.lean"], true)?;
    let audit: Audit = serde_json::from_slice(&fs::read(result)?)
        .map_err(|e| Failure::Error(format!("invalid proof record: {e}")))?;
    if audit.theorem != proof_name
        || audit.statement.is_empty()
        || !allowed(&audit.axioms)
        || (evidence && !audit.complete(spec_name, &done))
    {
        return Err(Failure::Error(
            "unexpected proof identity, dependencies or axioms".into(),
        ));
    }
    Ok(audit)
}
