use super::project::{self, Project, Tools};
use super::{Job, Set};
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
        let output = Command::new("/usr/bin/sandbox-exec")
            .current_dir(self.dir)
            .env_clear()
            .env("HOME", self.dir)
            .env("LEAN_PATH", self.dir)
            .env("LEAN_SRC_PATH", self.dir)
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
        self.compile(name, true)?;
        stack.remove(name);
        done.insert(name.to_owned());
        Ok(())
    }
}

pub fn prove(job: &Job, project: &Project, tools: &Tools, graph: &str) -> Result<Audit, Failure> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().canonicalize()?;
    let run = Run { dir: &path, tools };
    let version = run.lean(&["--githash"], false)?;
    if version.trim() != "611c117bfaf7b7ae1cfcf246ce6fba31e8f509e9" {
        return Err(Failure::Error(format!("wrong Lean revision {version}")));
    }
    for (name, data) in [
        ("Alunan", project::SEMANTICS),
        ("Subject", graph),
        ("Audit", project::AUDIT),
    ] {
        fs::write(path.join(format!("{name}.lean")), data)?;
        run.compile(name, false)?;
    }
    for (file, data) in &project.files {
        if file.ends_with(".lean") {
            fs::write(path.join(file), data)?;
        }
    }
    let spec = project::module(&job.spec);
    let proof = project::module(&job.proof);
    let mut done = Set::new();
    for module in [spec, proof] {
        run.visit(module, project, &mut done, &mut Set::new())?;
    }
    let check = format!(
        "import Audit\nimport Subject\nimport {spec}\nimport {proof}\n\nexample : Alunan.V3.Program → Prop := {}\nexample : {} Subject.program := {}\n#record_proof {}\n",
        job.spec, job.spec, job.proof, job.proof
    );
    fs::write(path.join("CheckProof.lean"), check)?;
    let result = path.join("audit.json");
    if result.exists() {
        return Err(Failure::Error("unexpected prior proof record".into()));
    }
    run.lean(&["CheckProof.lean"], true)?;
    let audit: Audit = serde_json::from_slice(&fs::read(result)?)
        .map_err(|e| Failure::Error(format!("invalid proof record: {e}")))?;
    if audit.theorem != job.proof
        || audit.statement.is_empty()
        || audit
            .axioms
            .iter()
            .any(|a| !matches!(a.as_str(), "propext" | "Classical.choice" | "Quot.sound"))
    {
        return Err(Failure::Error("unexpected proof identity or axioms".into()));
    }
    Ok(audit)
}
