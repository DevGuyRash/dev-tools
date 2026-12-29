//! Observations only. Neither admission nor retry decisions consult these fields.
use super::*;
use std::process::ExitStatus;
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct Executions(Mutex<BTreeMap<String, Execution>>);

#[derive(Clone, Default, Serialize)]
pub(crate) struct Execution {
    phase: &'static str,
    resource_wait_ms: u64,
    approval_ms: u64,
    attempts: Vec<Attempt>,
    omitted_attempts: usize,
    #[serde(skip)]
    yay: bool,
}

#[derive(Clone, Serialize)]
struct Attempt {
    phase: &'static str,
    program: String,
    elapsed_ms: Option<u64>,
    outcome: &'static str,
    exit_code: Option<i32>,
    signal: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    transactions: Option<Transactions>,
}

#[derive(Clone, Default, Serialize)]
struct Transactions {
    completed: Vec<Vec<String>>,
    unconfirmed: Vec<String>,
    #[serde(skip)]
    start: usize,
    omitted_actions: usize,
    omitted_transactions: usize,
}

impl Transactions {
    fn observe(&mut self, line: &str) {
        let line = line.trim();
        match pacman_event(line) {
            Some(PacmanEvent::Start) => self.start = self.unconfirmed.len(),
            Some(PacmanEvent::PostTransaction) if self.unconfirmed.len() > self.start => {
                let actions = self.unconfirmed.split_off(self.start);
                if self.completed.len() < 8 {
                    self.completed.push(actions);
                } else {
                    self.omitted_transactions += 1;
                }
            }
            Some(PacmanEvent::Action(_)) => {
                if self.unconfirmed.len() < 32 {
                    self.unconfirmed.push(bounded_structured_text(line));
                } else {
                    self.omitted_actions += 1;
                }
            }
            _ => {}
        }
    }
}

impl Executions {
    fn update(&self, task: &str, f: impl FnOnce(&mut Execution)) {
        if let Ok(mut tasks) = self.0.lock() {
            f(tasks.entry(task.to_owned()).or_default());
        }
    }

    pub(super) fn snapshot(&self, task: &str) -> Execution {
        self.0
            .lock()
            .ok()
            .and_then(|tasks| tasks.get(task).cloned())
            .unwrap_or(Execution {
                phase: "not_started",
                ..Default::default()
            })
    }

    pub(super) fn start(&self, spec: &TaskSpec, resource_wait: Duration) {
        self.update(&spec.id, |task| {
            task.phase = "admission";
            task.resource_wait_ms = resource_wait.as_millis() as u64;
            task.yay = matches!(&spec.kind, TaskKind::Command(cmd) if cmd.report_parser == Some(BuiltinReportParser::Yay));
        });
    }

    pub(super) fn observes_transactions(&self, task: &str) -> bool {
        self.0
            .lock()
            .is_ok_and(|tasks| tasks.get(task).is_some_and(|e| e.yay))
    }

    pub(super) fn line(&self, task: &str, line: &str) {
        if let Ok(mut tasks) = self.0.lock() {
            if let Some(tx) = tasks
                .get_mut(task)
                .and_then(|task| task.attempts.last_mut())
                .and_then(|attempt| attempt.transactions.as_mut())
            {
                tx.observe(line);
            }
        }
    }
}

impl SyncContext {
    pub(super) fn phase(&self, task: &str, phase: &'static str) {
        if let Some(log) = &self.run_log {
            log.executions.update(task, |e| e.phase = phase);
        }
    }

    pub(super) fn approval<T>(&self, task: &str, f: impl FnOnce() -> T) -> T {
        self.phase(task, "approval");
        let start = Instant::now();
        let result = f();
        if let Some(log) = &self.run_log {
            log.executions.update(task, |e| {
                e.approval_ms += start.elapsed().as_millis() as u64
            });
        }
        result
    }

    pub(super) fn exit_callback(
        &self,
        runtime: &Arc<RuntimeControl>,
        task: &str,
        program: &str,
    ) -> crate::util::process::ExitCallback {
        let runtime = runtime.clone();
        let task = task.to_string();
        let log = self.run_log.clone();
        let start = Instant::now();
        if let Some(log) = &log {
            log.executions.update(&task, |e| {
                if e.attempts.len() == 32 {
                    e.attempts.remove(1);
                    e.omitted_attempts += 1;
                }
                e.attempts.push(Attempt {
                    phase: e.phase,
                    program: bounded_structured_text(
                        Path::new(program)
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or(program),
                    ),
                    elapsed_ms: None,
                    outcome: "unknown",
                    exit_code: None,
                    signal: None,
                    transactions: (e.yay
                        && matches!(
                            e.phase,
                            "primary"
                                | "recovery_resume"
                                | "recovery_package"
                                | "recovery_retirement"
                                | "retry"
                        ))
                    .then(Transactions::default),
                });
            });
        }
        Arc::new(move |status: Option<ExitStatus>| {
            runtime.clear_spawn(&task);
            if let Some(log) = &log {
                log.executions.update(&task, |e| {
                    if let Some(attempt) = e.attempts.last_mut() {
                        attempt.elapsed_ms = Some(start.elapsed().as_millis() as u64);
                        attempt.exit_code = status.and_then(|status| status.code());
                        #[cfg(unix)]
                        {
                            use std::os::unix::process::ExitStatusExt;
                            attempt.signal = status.and_then(|status| status.signal());
                        }
                        attempt.outcome = if attempt.exit_code.is_some() {
                            "exited"
                        } else if attempt.signal.is_some() {
                            "signaled"
                        } else {
                            "unknown"
                        };
                    }
                });
            }
        })
    }
}
