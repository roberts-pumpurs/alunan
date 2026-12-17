//! One borrowed stream. Only operations forwarded to the root use this
//! provider. Installed Alunan handlers still run through Scope::method.
use super::*;
use crate::{
    effects::{Effect, Service},
    explicit::sources::Sources,
    host,
};
use serde::{Deserialize, Serialize};

const WORK: usize = 8 * 1024 * 1024;
const REQUESTS: usize = 4096;
const DEPTH: usize = 32;

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Exchange {
    input: Vec<u8>,
    output: Vec<u8>,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Schedule {
    read: usize,
    write: usize,
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StreamPlan {
    pub setup: Exchange,
    pub finish: Exchange,
    pub schedules: Vec<Schedule>,
}

impl StreamPlan {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=16).contains(&self.schedules.len())
            || self.schedules.iter().any(|s| s.read == 0 || s.write == 0)
        {
            return Err("TCP replay needs 1 to 16 positive read/write limits".into());
        }
        Ok(())
    }
}

#[derive(Serialize, PartialEq)]
pub(crate) struct Run {
    schedule: Schedule,
    outcome: Outcome,
    work: usize,
    work_limit: usize,
    depth_limit: usize,
    request_limit: usize,
    events: Vec<Event>,
    diagnostic: Option<String>,
}

#[derive(Serialize, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Matched,
    Mismatch,
    Unknown,
    Unsupported,
}

#[derive(Serialize, PartialEq)]
struct Event {
    occurrence: usize,
    phase: usize,
    operation: String,
    requested: usize,
    transferred: usize,
    site: String,
}

impl Run {
    pub fn status(&self) -> u8 {
        match self.outcome {
            Outcome::Matched => 0,
            Outcome::Mismatch => 1,
            Outcome::Unknown | Outcome::Unsupported => 2,
        }
    }

    pub fn emit(&self) {
        eprintln!(
            "TCP replay {:?} (read {}, write {}, {} requests)",
            self.outcome,
            self.schedule.read,
            self.schedule.write,
            self.events.len()
        );
        if let Some(reason) = &self.diagnostic {
            eprintln!("{reason}");
            if let Some(last) = self.events.last() {
                eprintln!(
                    "Last request {} {} at {}",
                    last.occurrence, last.operation, last.site
                );
            }
        }
    }
}

pub(super) struct Tcp<'a> {
    services: Vec<&'a Service>,
    sources: &'a Sources,
    phases: &'a [&'a Exchange],
    phase: usize,
    read: usize,
    written: usize,
    run: Run,
}

impl Tcp<'_> {
    fn complete(&self) -> bool {
        let phase = self.phases[self.phase];
        self.read == phase.input.len() && self.written == phase.output.len()
    }

    fn advance(&mut self) {
        while self.complete() && self.phase + 1 < self.phases.len() {
            self.phase += 1;
            self.read = 0;
            self.written = 0;
        }
    }

    fn mismatch(&mut self, reason: &str) -> Aborted {
        let phase = match self.phase {
            0 => "setup".into(),
            i if i + 1 == self.phases.len() => "finish".into(),
            i => format!("step {i}"),
        };
        self.run.outcome = Outcome::Mismatch;
        self.run.diagnostic = Some(format!(
            "{phase}, read {}, written {}: {reason}",
            self.read, self.written
        ));
        Aborted
    }

    pub(super) fn request(
        &mut self,
        provider: usize,
        slot: usize,
        args: &[LocalId],
        scope: &Scope<'_>,
        stack: &mut [Value<'_>],
        span: &Span,
    ) -> Result<usize, Aborted> {
        if self.run.events.len() >= REQUESTS {
            self.run.outcome = Outcome::Unknown;
            return Err(Aborted);
        }
        let service = self.services[provider];
        let op = service.operations[slot].name.as_str();
        if op != "write"
            || self.complete()
                && self
                    .phases
                    .get(self.phase + 1)
                    .is_some_and(|p| p.input.is_empty())
        {
            self.advance();
        }
        let (i, (file, _, base)) = self
            .sources
            .diagnostic_sources()
            .enumerate()
            .take_while(|(_, (_, _, base))| *base <= span.start)
            .last()
            .ok_or(Aborted)?;
        let range = self
            .sources
            .original_span(i, span.start - base..span.end - base);
        let site = format!("{}:{}..{}", file.display(), range.start, range.end);
        let mut event = Event {
            occurrence: self.run.events.len() + 1,
            phase: self.phase,
            operation: format!("{}.{op}", host::name(&service.name)),
            requested: 0,
            transferred: 0,
            site,
        };
        let phase = self.phases[self.phase];
        let result = match (op, args) {
            ("read", [_, dest]) => {
                let dest = writable(stack, scope.slot(*dest));
                event.requested = dest.len();
                let n = dest
                    .len()
                    .min(self.run.schedule.read)
                    .min(phase.input.len() - self.read);
                if n == 0 && !dest.is_empty() {
                    Err(self.mismatch("read before the expected reply or past the final input"))
                } else {
                    dest[..n].copy_from_slice(&phase.input[self.read..self.read + n]);
                    self.read += n;
                    Ok(n)
                }
            }
            ("wait", [_]) if self.read == phase.input.len() => {
                Err(self.mismatch("wait without available input"))
            }
            ("wait", [_]) => Ok(0),
            ("write", [_, data]) => {
                let bytes = stack[scope.slot(*data)].bytes(stack);
                event.requested = bytes.len();
                let n = bytes.len().min(self.run.schedule.write);
                if self.read != phase.input.len() {
                    Err(self.mismatch("write before consuming the input"))
                } else if let Some((i, actual)) = bytes[..n]
                    .iter()
                    .enumerate()
                    .find(|(i, b)| phase.output.get(self.written + i) != Some(*b))
                {
                    let offset = self.written + i;
                    let expected = phase
                        .output
                        .get(offset)
                        .map_or_else(|| "end of reply".into(), |b| format!("0x{b:02x}"));
                    Err(self.mismatch(&format!(
                        "output byte {offset}: expected {expected}, got 0x{actual:02x}"
                    )))
                } else {
                    self.written += n;
                    Ok(n)
                }
            }
            _ => Err(Aborted),
        };
        if let Ok(n) = result {
            event.transferred = n;
        }
        self.run.events.push(event);
        result
    }
}

impl Program {
    fn stream_services(&self, entry: usize) -> Result<Vec<&Service>, String> {
        let sig = &self.signatures[entry];
        if !matches!(&sig.params[..], [(_, Ty::SelfRef(record, None))]
            if self.aliases.record(host::STREAM) == Some(*record)
            && self.aliases.visibility.toolchain(&self.aliases.records.get(*record).span))
            || sig.result != Ty::Unit
            || !sig.captures.is_empty()
            || !sig.callbacks.is_empty()
            || !sig.predicates.is_empty()
            || !sig.limits.is_empty()
        {
            return Err("TCP replay requires fn(&TcpStream) -> Unit".into());
        }
        let mut services = vec![];
        for effect in &sig.needs {
            match *effect {
                Effect::Stall | Effect::Suspend => {}
                Effect::User(i)
                    if matches!(
                        self.interfaces[i].name.as_str(),
                        "zzAluHostNetReceive" | "zzAluHostNetSend"
                    ) =>
                {
                    services.push(&self.interfaces[i])
                }
                _ => {
                    return Err(
                        "TCP replay allows only NetReceive, NetSend, Stall and Suspend".into(),
                    );
                }
            }
        }
        Ok(services)
    }

    pub(crate) fn validate_tcp(&self, entry: usize) -> Result<(), String> {
        self.stream_services(entry).map(drop)
    }

    pub(crate) fn replay_tcp(
        &self,
        entry: usize,
        sources: &Sources,
        phases: &[&Exchange],
        schedule: Schedule,
    ) -> Result<Run, String> {
        let tcp = Tcp {
            services: self.stream_services(entry)?,
            sources,
            phases,
            phase: 0,
            read: 0,
            written: 0,
            run: Run {
                schedule,
                outcome: Outcome::Unsupported,
                work: 0,
                work_limit: WORK,
                depth_limit: DEPTH,
                request_limit: REQUESTS,
                events: vec![],
                diagnostic: None,
            },
        };
        let mut work = Work {
            tcp: Some(tcp),
            steps: WORK,
            depth: DEPTH,
            exhausted: false,
        };
        let scope = Scope {
            parent: None,
            base: 1,
            bindings: vec![],
            providers: &[],
            body: &self.bodies[entry],
        };
        let mut stack = vec![
            Value::Record(Box::new([Value::Scalar(0)])),
            Value::Receiver(0),
        ];
        let mut io = Io {
            input: &mut io::empty(),
            output: &mut io::sink(),
            diagnostics: &mut io::sink(),
        };
        let result =
            self.interpret::<false, true>(entry, scope, &mut stack, &mut [], &mut io, &mut work);
        let mut tcp = work.tcp.unwrap();
        tcp.run.work = WORK - work.steps;
        if result.is_ok() {
            tcp.advance();
            if tcp.complete() {
                tcp.run.outcome = Outcome::Matched;
            } else {
                tcp.mismatch("returned before finishing the exchange");
            }
        } else if work.exhausted || tcp.run.outcome == Outcome::Unknown {
            tcp.run.outcome = Outcome::Unknown;
            tcp.run.diagnostic =
                Some("TCP replay exceeded its work, depth or request limit".into());
        }
        Ok(tcp.run)
    }
}
