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
const MAX_RUNS: usize = 64;
// Keep the event history bounded by the original single-trace maximum.
const JOB_REQUESTS: usize = MAX_RUNS * REQUESTS;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
enum Stop {
    CancelWait,
    CancelRead,
    TimeoutRead,
    Eof,
    CancelWrite,
    TimeoutWrite,
    WriteZero,
}

impl Stop {
    fn writing(self) -> bool {
        matches!(
            self,
            Self::CancelWrite | Self::TimeoutWrite | Self::WriteZero
        )
    }

    fn result(self) -> Result<usize, Failure> {
        match self {
            Self::CancelRead | Self::CancelWait => Err(Failure::ReadCancelled),
            Self::TimeoutRead => Err(Failure::Read(io::ErrorKind::TimedOut)),
            Self::CancelWrite => Err(Failure::WriteCancelled),
            Self::TimeoutWrite => Err(Failure::Write(io::ErrorKind::TimedOut)),
            Self::Eof | Self::WriteZero => Ok(0),
        }
    }
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Interruption {
    stop: Stop,
    after: usize,
    reply: Vec<u8>,
}

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Exchange {
    input: Vec<u8>,
    output: Vec<u8>,
    interruptions: Vec<Interruption>,
}

impl Exchange {
    pub fn validate(&self) -> Result<(), String> {
        if self.interruptions.len() >= MAX_RUNS {
            return Err("too many TCP interruptions in one phase".into());
        }
        for (i, alternative) in self.interruptions.iter().enumerate() {
            let Interruption { stop, after, reply } = alternative;
            let len = if stop.writing() {
                self.output.len()
            } else {
                self.input.len()
            };
            if *after >= len
                || stop.writing() && !reply.is_empty()
                || self.interruptions[..i]
                    .iter()
                    .any(|a| a.stop == *stop && a.after == *after)
            {
                return Err(format!(
                    "invalid or repeated TCP interruption {stop:?} after {after} bytes"
                ));
            }
        }
        Ok(())
    }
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
    schedules: Vec<Schedule>,
}

impl StreamPlan {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=16).contains(&self.schedules.len())
            || self.schedules.iter().any(|s| s.read == 0 || s.write == 0)
        {
            return Err("TCP replay needs 1 to 16 positive read/write limits".into());
        }
        self.setup.validate()?;
        self.finish.validate()
    }

    pub fn validate_path(&self, phases: &[&Exchange]) -> Result<usize, String> {
        let cases = 1 + phases.iter().map(|p| p.interruptions.len()).sum::<usize>();
        if cases > MAX_RUNS / self.schedules.len() {
            return Err(format!("TCP replay exceeds {MAX_RUNS} runs per trace"));
        }
        Ok(cases * self.schedules.len())
    }
}

#[derive(Serialize, PartialEq)]
struct Injection {
    phase: usize,
    stop: Stop,
    after: usize,
}

#[derive(Serialize, PartialEq)]
pub(crate) struct Run {
    interruption: Option<Injection>,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    stop: Option<Stop>,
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
        if let Some(i) = &self.interruption {
            eprint!("Phase {} {:?} after {} bytes. ", i.phase, i.stop, i.after);
        }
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
    // An interrupted run ends in its selected phase. The preceding phases
    // always use the ordinary stream contract.
    terminal: Option<(usize, &'a Interruption)>,
    injected: bool,
    phase: usize,
    read: usize,
    written: usize,
    run: Run,
}

impl Tcp<'_> {
    fn interruption(&self) -> Option<&Interruption> {
        let (index, stop) = self.terminal?;
        (self.phase == index).then_some(stop)
    }

    fn complete(&self) -> bool {
        if let Some(i) = self.interruption() {
            return self.injected && (i.stop.writing() || self.written == i.reply.len());
        }
        let phase = self.phases[self.phase];
        self.read == phase.input.len() && self.written == phase.output.len()
    }

    fn advance(&mut self) {
        while self.interruption().is_none() && self.complete() && self.phase + 1 < self.phases.len()
        {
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
    ) -> Result<Value<'static>, Aborted> {
        if self.run.events.len() >= REQUESTS {
            self.run.outcome = Outcome::Unknown;
            return Err(Aborted);
        }
        let service = self.services[provider];
        let op = service.operations[slot].name.as_str();
        if !matches!(op, "write" | "writeBefore")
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
            stop: None,
            site,
        };
        let expired = if let [_, deadline, _, ..] = args {
            let (slot, field) = field_slot(stack, scope.slot(*deadline), 0);
            let Value::Record(fields) = &stack[slot] else {
                return Err(Aborted);
            };
            fields[field].scalar() == 0
        } else {
            false
        };
        let result = match (op, args) {
            ("deadline", [_, millis]) => {
                // Model time stays at zero. The trace selects timeouts at
                // byte offsets. A zero-duration deadline is already due.
                self.run.events.push(event);
                let until = stack[scope.slot(*millis)].scalar();
                return Ok(Value::Record(Box::new([Value::Scalar(until)])));
            }
            ("read", [_, dest])
            | ("readBefore", [_, _, dest])
            | ("readUntilBefore", [_, _, _, dest]) => {
                let delimiter = match args {
                    [_, _, byte, _] => Some(stack[scope.slot(*byte)].scalar() as u8),
                    _ => None,
                };
                let dest = writable(stack, scope.slot(*dest));
                event.requested = dest.len();
                if dest.is_empty() {
                    Ok(Ok(0))
                } else if expired {
                    Ok(Err(Failure::Read(io::ErrorKind::TimedOut)))
                } else {
                    self.receive(Some(dest), delimiter, &mut event)
                }
            }
            ("wait", [_]) => self.receive(None, None, &mut event),
            ("write", [_, data]) | ("writeBefore", [_, _, data]) => {
                let bytes = stack[scope.slot(*data)].bytes(stack);
                event.requested = bytes.len();
                if bytes.is_empty() {
                    Ok(Ok(0))
                } else if expired {
                    Ok(Err(Failure::Write(io::ErrorKind::TimedOut)))
                } else {
                    self.send(bytes, &mut event)
                }
            }
            _ => Err(Aborted),
        };
        if let Ok(Ok(n)) = result {
            event.transferred = n;
        }
        self.run.events.push(event);
        result.map(Value::plain)
    }

    fn inject(&mut self, stop: Stop, event: &mut Event) -> Result<usize, Failure> {
        self.injected = true;
        event.stop = Some(stop);
        stop.result()
    }

    fn receive(
        &mut self,
        dest: Option<&mut [u8]>,
        delimiter: Option<u8>,
        event: &mut Event,
    ) -> Result<Result<usize, Failure>, Aborted> {
        if self.injected {
            return Err(self.mismatch("receive after terminal interruption"));
        }
        let input = &self.phases[self.phase].input;
        let mut end = input.len();
        if let Some(i) = self.interruption().filter(|i| !i.stop.writing()) {
            end = i.after;
            if self.read == end {
                return match (i.stop, dest) {
                    (Stop::CancelWait, Some(_)) => Err(self.mismatch("expected wait before read")),
                    (Stop::CancelWait, None) | (_, Some(_)) => Ok(self.inject(i.stop, event)),
                    // Readiness does not guarantee that the following read succeeds.
                    (_, None) => Ok(Ok(0)),
                };
            }
        }
        if self.read == end {
            return Err(self.mismatch("receive before the expected reply or past the final input"));
        }
        let Some(dest) = dest else { return Ok(Ok(0)) };
        let n = dest.len().min(self.run.schedule.read).min(end - self.read);
        let available = &input[self.read..self.read + n];
        let n = delimiter
            .and_then(|byte| available.iter().position(|&b| b == byte))
            .map_or(n, |i| i + 1);
        dest[..n].copy_from_slice(&available[..n]);
        self.read += n;
        Ok(Ok(n))
    }

    fn send(&mut self, bytes: &[u8], event: &mut Event) -> Result<Result<usize, Failure>, Aborted> {
        let phase = self.phases[self.phase];
        let output = match self.interruption() {
            Some(i) if self.injected && !i.stop.writing() => &i.reply,
            Some(_) if self.injected => {
                return Err(self.mismatch("write after terminal write failure"));
            }
            _ if self.read != phase.input.len() => {
                return Err(self.mismatch("write before consuming the input"));
            }
            _ => &phase.output,
        };
        // Compare the request even when only a prefix succeeds.
        if let Some((i, actual)) = bytes
            .iter()
            .enumerate()
            .find(|(i, b)| output.get(self.written + i) != Some(*b))
        {
            let offset = self.written + i;
            let expected = output
                .get(offset)
                .map_or_else(|| "end of reply".into(), |b| format!("0x{b:02x}"));
            return Err(self.mismatch(&format!(
                "output byte {offset}: expected {expected}, got 0x{actual:02x}"
            )));
        }
        let mut n = bytes.len().min(self.run.schedule.write);
        if let Some(i) = self.interruption().filter(|i| i.stop.writing()) {
            if self.written == i.after {
                return Ok(self.inject(i.stop, event));
            }
            n = n.min(i.after - self.written);
        }
        self.written += n;
        Ok(Ok(n))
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
        plan: &StreamPlan,
        requests: &mut usize,
    ) -> Result<Vec<Run>, String> {
        let mut runs = vec![];
        let mut record = |run: Run| -> Result<(), String> {
            *requests += run.events.len();
            if *requests > JOB_REQUESTS {
                return Err(format!(
                    "TCP replay exceeds {JOB_REQUESTS} requests across paths"
                ));
            }
            runs.push(run);
            Ok(())
        };
        for &schedule in &plan.schedules {
            record(self.run_tcp(entry, sources, phases, schedule, None)?)?;
            for (index, phase) in phases.iter().enumerate() {
                for interruption in &phase.interruptions {
                    record(self.run_tcp(
                        entry,
                        sources,
                        phases,
                        schedule,
                        Some((index, interruption)),
                    )?)?;
                }
            }
        }
        Ok(runs)
    }

    fn run_tcp(
        &self,
        entry: usize,
        sources: &Sources,
        phases: &[&Exchange],
        schedule: Schedule,
        terminal: Option<(usize, &Interruption)>,
    ) -> Result<Run, String> {
        let tcp = Tcp {
            services: self.stream_services(entry)?,
            sources,
            phases,
            terminal,
            injected: false,
            phase: 0,
            read: 0,
            written: 0,
            run: Run {
                schedule,
                interruption: terminal.map(|(phase, i)| Injection {
                    phase,
                    stop: i.stop,
                    after: i.after,
                }),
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
