//! What was answered and measured, as the file for the developers and as the one line that a new
//! process gets when the program had to be started again.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const FILE: &str = "mara-check-result.txt";
/// Steps one can answer. The page after them is the end.
pub const STEPS: usize = 12;
const MOST_EVENTS: usize = 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    #[default]
    Open,
    Right,
    Wrong,
    Skipped,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Waiting,
    Ok,
    Differs,
    /// A number for the file, nothing to judge. Not shown.
    Info,
}

/// One thing the program looks at by itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Check {
    pub key: String,
    pub label: String,
    pub status: Status,
    pub detail: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StepRecord {
    pub answer: Answer,
    pub note: String,
    pub time: String,
    pub checks: Vec<Check>,
    pub events: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    /// What the start of the file says about the computer.
    pub facts: Vec<(String, String)>,
    pub steps: Vec<StepRecord>,
    pub current: usize,
    /// The steps to go through, in rising order. Never empty.
    pub asked: Vec<usize>,
}

impl Default for Record {
    fn default() -> Self {
        Self {
            facts: Vec::new(),
            steps: vec![StepRecord::default(); STEPS],
            current: 0,
            asked: (0..STEPS).collect(),
        }
    }
}

/// The steps named after `--steps`, as in `--steps 1,2,5`. `None` without it, or if it names none.
pub fn asked(arguments: impl IntoIterator<Item = String>) -> Option<Vec<usize>> {
    let mut arguments = arguments.into_iter();
    let list = loop {
        let argument = arguments.next()?;
        if argument == "--steps" {
            break arguments.next()?;
        }
        if let Some(list) = argument.strip_prefix("--steps=") {
            break list.to_owned();
        }
    };
    let numbers = list.split(',').filter_map(|n| n.trim().parse().ok());
    let steps: std::collections::BTreeSet<usize> = numbers
        .filter(|n| (1..=STEPS).contains(n))
        .map(|n| n - 1)
        .collect();
    (!steps.is_empty()).then(|| steps.into_iter().collect())
}

impl Answer {
    const ALL: [Self; 4] = [Self::Open, Self::Right, Self::Wrong, Self::Skipped];

    fn word(self) -> &'static str {
        match self {
            Self::Open => "not answered",
            Self::Right => "looks right",
            Self::Wrong => "SOMETHING IS WRONG",
            Self::Skipped => "skipped",
        }
    }
}

impl Status {
    const ALL: [Self; 4] = [Self::Waiting, Self::Ok, Self::Differs, Self::Info];

    fn word(self) -> &'static str {
        match self {
            Self::Waiting => "not done",
            Self::Ok => "ok",
            Self::Differs => "DIFFERS",
            Self::Info => "value",
        }
    }
}

impl Record {
    /// For these steps only.
    pub fn of(asked: Vec<usize>) -> Self {
        Self {
            current: asked.first().copied().unwrap_or(0),
            asked,
            ..Self::default()
        }
    }

    /// The one to go to after `step`, or the last page.
    pub fn after(&self, step: usize) -> usize {
        let mut later = self.asked.iter().filter(|&&s| s > step);
        later.next().copied().unwrap_or(STEPS)
    }

    pub fn before(&self, step: usize) -> Option<usize> {
        self.asked.iter().rev().find(|&&s| s < step).copied()
    }

    /// The steps asked for, with their numbers.
    pub fn shown(&self) -> impl Iterator<Item = (usize, &StepRecord)> {
        self.asked.iter().map(|&i| (i, &self.steps[i]))
    }

    pub fn set_fact(&mut self, name: &str, value: String) {
        match self.facts.iter_mut().find(|(n, _)| n == name) {
            Some(fact) => fact.1 = value,
            None => self.facts.push((name.into(), value)),
        }
    }

    pub fn fact(&self, name: &str) -> Option<&str> {
        let fact = self.facts.iter().find(|(n, _)| n == name)?;
        Some(&fact.1)
    }

    pub fn check(&self, step: usize, key: &str) -> Option<&Check> {
        self.steps.get(step)?.checks.iter().find(|c| c.key == key)
    }

    pub fn set_check(&mut self, step: usize, check: Check) {
        let checks = &mut self.steps[step].checks;
        match checks.iter_mut().find(|c| c.key == check.key) {
            Some(old) => *old = check,
            None => checks.push(check),
        }
    }

    pub fn event(&mut self, step: usize, text: String) {
        let events = &mut self.steps[step].events;
        if events.len() < MOST_EVENTS {
            events.push(format!("{} {text}", now()));
        } else if events.len() == MOST_EVENTS {
            events.push("more events followed".into());
        }
    }

    /// Whether anything happened that is worth a file.
    pub fn begun(&self) -> bool {
        self.steps.iter().any(|s| {
            s.answer != Answer::Open
                || !s.errors.is_empty()
                || s.checks
                    .iter()
                    .any(|c| matches!(c.status, Status::Ok | Status::Differs))
        })
    }

    pub fn report(&self, names: &[&str]) -> String {
        let mut out = String::from("Mara desktop check\n==================\n\n");
        for (name, value) in &self.facts {
            out += &format!("{name}: {value}\n");
        }
        let count = |answer| self.shown().filter(|(_, s)| s.answer == answer).count();
        out += &format!(
            "Answers: {} look right, {} wrong, {} skipped, {} not answered\n",
            count(Answer::Right),
            count(Answer::Wrong),
            count(Answer::Skipped),
            count(Answer::Open)
        );
        for (i, step) in self.shown() {
            let name = names.get(i).copied().unwrap_or_default();
            out += &format!("\n{}. {name}\n", i + 1);
            out += &format!("   answer: {}", step.answer.word());
            if !step.time.is_empty() {
                out += &format!(" ({})", step.time);
            }
            out.push('\n');
            if !step.note.is_empty() {
                out += &format!("   note: {}\n", step.note.replace('\n', "\n         "));
            }
            for error in &step.errors {
                out += &format!("   ERROR: {error}\n");
            }
            for check in &step.checks {
                out += &format!("   [{}] {}", check.status.word(), check.label);
                if !check.detail.is_empty() {
                    out += &format!(": {}", check.detail);
                }
                out.push('\n');
            }
            for event in &step.events {
                out += &format!("   event {event}\n");
            }
        }
        without_user(&out)
    }

    /// Everything in one line.
    pub fn pack(&self) -> String {
        let mut out = Vec::new();
        let count = |out: &mut Vec<String>, n: usize| out.push(n.to_string());
        count(&mut out, self.current);
        count(&mut out, self.asked.len());
        for &step in &self.asked {
            count(&mut out, step);
        }
        count(&mut out, self.facts.len());
        for (name, value) in &self.facts {
            out.extend([name.clone(), value.clone()]);
        }
        for step in &self.steps {
            count(&mut out, step.answer as usize);
            out.extend([step.note.clone(), step.time.clone()]);
            count(&mut out, step.checks.len());
            for check in &step.checks {
                out.extend([check.key.clone(), check.label.clone(), check.detail.clone()]);
                count(&mut out, check.status as usize);
            }
            for list in [&step.events, &step.errors] {
                count(&mut out, list.len());
                out.extend(list.iter().cloned());
            }
        }
        let quoted = out.iter().map(|part| {
            part.replace('\\', "\\\\")
                .replace('\t', "\\t")
                .replace('\n', "\\n")
                .replace('\r', "")
        });
        quoted.collect::<Vec<_>>().join("\t")
    }

    pub fn unpack(line: &str) -> Option<Self> {
        let mut parts = line.split('\t').map(|part| {
            let mut out = String::new();
            let mut letters = part.chars();
            while let Some(c) = letters.next() {
                out.push(match c {
                    '\\' => match letters.next() {
                        Some('t') => '\t',
                        Some('n') => '\n',
                        _ => '\\',
                    },
                    c => c,
                });
            }
            out
        });
        let mut next = move || parts.next();
        let number = |text: Option<String>| text?.parse::<usize>().ok();
        let mut record = Self {
            current: number(next())?,
            ..Self::default()
        };
        record.asked.clear();
        for _ in 0..number(next())? {
            record
                .asked
                .push(number(next()).filter(|&step| step < STEPS)?);
        }
        for _ in 0..number(next())? {
            record.facts.push((next()?, next()?));
        }
        for step in &mut record.steps {
            step.answer = *Answer::ALL.get(number(next())?)?;
            (step.note, step.time) = (next()?, next()?);
            for _ in 0..number(next())? {
                step.checks.push(Check {
                    key: next()?,
                    label: next()?,
                    detail: next()?,
                    status: *Status::ALL.get(number(next())?)?,
                });
            }
            for list in [&mut step.events, &mut step.errors] {
                for _ in 0..number(next())? {
                    list.push(next()?);
                }
            }
        }
        Some(record)
    }
}

/// The time of day. Without the time zone, which std does not know.
pub fn now() -> String {
    let passed = SystemTime::now().duration_since(UNIX_EPOCH);
    let seconds = passed.map_or(0, |d| d.as_secs());
    let (h, m, s) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    format!("{h:02}:{m:02}:{s:02} UTC")
}

/// Error texts of the system can hold paths, and those the name of the user.
fn without_user(text: &str) -> String {
    let homes = ["USERPROFILE", "HOME"].map(|name| std::env::var(name).unwrap_or_default());
    homes
        .iter()
        .filter(|home| home.len() > 3)
        .fold(text.to_owned(), |text, home| {
            text.replace(home.as_str(), "(user folder)")
                .replace(&home.replace('\\', "/"), "(user folder)")
        })
}

/// Where the file may go, best first: beside the program, else the temporary folder.
pub fn folders() -> Vec<PathBuf> {
    let temporary =
        std::env::var_os(crate::TEMPORARY).map_or_else(std::env::temp_dir, PathBuf::from);
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    beside.into_iter().chain([temporary]).collect()
}

/// Writes the report into the first folder that allows it.
pub fn write(text: &str, folders: &[PathBuf]) -> Result<PathBuf, String> {
    let mut error = String::from("no folder");
    for folder in folders {
        let path = folder.join(FILE);
        // Windows line ends, for every editor there.
        match std::fs::write(&path, text.replace('\n', "\r\n")) {
            Ok(()) => return Ok(path),
            Err(e) => error = e.to_string(),
        }
    }
    Err(error)
}

/// Gives the file of an earlier run another name, so that it is not lost.
pub fn keep_earlier(folders: &[PathBuf]) {
    for folder in folders {
        let path = folder.join(FILE);
        let free = (1..100)
            .map(|n| folder.join(format!("mara-check-result-earlier-{n}.txt")))
            .find(|p| !p.exists());
        if let Some(free) = free.filter(|_| path.exists()) {
            // If that fails, the new answers matter more.
            let _ = std::fs::rename(&path, free);
        }
    }
}
