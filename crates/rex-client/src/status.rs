//! What a block says about itself: title, folder, running program, reported status.

use std::time::SystemTime;

use serde::Deserialize;
use serde_json::Value;

use crate::view::or_default;

/// The status of one block. The server sends each part when it changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockStatus {
    /// Empty when no program set one.
    pub title: String,
    /// The folder a program reported: a `file://` URL or a plain path.
    pub pwd: Option<String>,
    /// The program in the foreground.
    pub process: Option<Process>,
    /// What programs reported with OSC 7501, sorted by id. The root record comes first.
    pub programs: Vec<Program>,
    /// Whether `programs` was read once. Before, an empty one means nothing.
    pub knows_programs: bool,
    /// The OSC 9;4 progress bar.
    pub progress: Option<Progress>,
    /// Set once the block's program has ended.
    pub exit_code: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Process {
    pub pid: i64,
    #[serde(default)]
    pub name: String,
    pub path: Option<String>,
    pub argv0: Option<String>,
    pub script: Option<String>,
    pub cwd: Option<String>,
    pub user_id: Option<u32>,
    pub user: Option<String>,
}

impl Process {
    /// Who runs the process, when it is not the user of this app, as with sudo. A server on this
    /// machine always runs as that user.
    pub fn other_user(&self) -> Option<String> {
        let id = self.user_id?;
        if id == rustix::process::getuid().as_raw() {
            return None;
        }
        Some(self.user.clone().unwrap_or_else(|| id.to_string()))
    }

    /// The text that names the process best.
    pub fn label(&self) -> &str {
        let better = self.script.as_deref().or(self.argv0.as_deref());
        better.unwrap_or(&self.name)
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Program {
    /// Empty for the root record.
    #[serde(default)]
    pub id: String,
    pub state: ProgramState,
    /// What a blocked program waits for: `permission`, `question` or `auth`.
    pub kind: Option<String>,
    pub progress: Option<u8>,
    pub app: Option<String>,
    pub effective_app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
    /// When the program said it.
    #[serde(default, deserialize_with = "time")]
    pub updated_at: Option<SystemTime>,
}

fn time<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<SystemTime>, D::Error> {
    let text = Option::<String>::deserialize(deserializer)?;
    let time = text.and_then(|text| text.parse::<jiff::Timestamp>().ok());
    Ok(time.and_then(|time| time.try_into().ok()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramState {
    Idle,
    Working,
    Done,
    Blocked,
    Error,
}

impl<'de> Deserialize<'de> for ProgramState {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Ok(match name.as_str() {
            "working" => ProgramState::Working,
            "done" => ProgramState::Done,
            "blocked" => ProgramState::Blocked,
            "error" => ProgramState::Error,
            _ => ProgramState::Idle,
        })
    }
}

/// `state` is `set`, `indeterminate`, `pause` or `error`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Progress {
    pub state: String,
    pub progress: Option<u8>,
}

/// The parts of a status that are read and updated apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Title,
    Pwd,
    Process,
    Programs,
}

impl Part {
    pub const ALL: [Part; 4] = [Part::Title, Part::Pwd, Part::Process, Part::Programs];

    /// The block method that reads this part.
    pub fn method(self) -> &'static str {
        match self {
            Part::Title => "title",
            Part::Pwd => "pwd",
            Part::Process => "process",
            Part::Programs => "program_status",
        }
    }
}

/// A status, with the place in the event stream of the last news about each part. A slow answer
/// must not hide a newer event.
#[derive(Debug, Default)]
pub(crate) struct Tracked {
    pub status: BlockStatus,
    seen: [u64; 4],
}

impl Tracked {
    /// Sequence numbers start again at 1 on each connection. The other parts are read again, but
    /// the server has no method for the progress: it comes back with the next report.
    pub fn reconnected(&mut self) {
        self.seen = [0; 4];
        self.status.progress = None;
    }

    /// Takes the answer to a part's method. `seq` is the last event before the server ran it.
    pub fn read(&mut self, part: Part, seq: u64, answer: &Value) {
        self.status.knows_programs |= part == Part::Programs;
        if self.seen[part as usize] > seq {
            return;
        }
        let status = &mut self.status;
        match part {
            Part::Title => status.title = text(answer, "title").unwrap_or_default(),
            Part::Pwd => status.pwd = text(answer, "pwd"),
            Part::Process => {
                status.process = field(answer, "foreground");
                let last_exit = answer.get("last_exit");
                status.exit_code = last_exit.and_then(exit_code);
            }
            Part::Programs => status.programs = field(answer, "records").unwrap_or_default(),
        }
    }

    /// Applies an event of the block. False when it is not about the status.
    pub fn event(&mut self, name: &str, seq: u64, payload: &Value) -> bool {
        let status = &mut self.status;
        let part = match name {
            "title_changed" => {
                status.title = text(payload, "title").unwrap_or_default();
                Part::Title
            }
            "pwd_changed" => {
                status.pwd = text(payload, "pwd");
                Part::Pwd
            }
            "process_changed" => {
                status.process = field(payload, "foreground");
                Part::Process
            }
            "child_exited" => {
                status.exit_code = exit_code(payload);
                Part::Process
            }
            "program_status_changed" => {
                if let Some(program) = field::<Program>(payload, "record") {
                    set_program(&mut status.programs, program);
                }
                Part::Programs
            }
            "program_status_removed" => {
                let ids: Vec<String> = field(payload, "ids").unwrap_or_default();
                status.programs.retain(|program| !ids.contains(&program.id));
                Part::Programs
            }
            "progress_report" => {
                let progress = Progress::deserialize(payload).ok();
                status.progress = progress.filter(|progress| progress.state != "remove");
                return true;
            }
            _ => return false,
        };
        self.seen[part as usize] = seq;
        true
    }
}

fn set_program(programs: &mut Vec<Program>, program: Program) {
    match programs.binary_search_by(|other| other.id.cmp(&program.id)) {
        Ok(at) => programs[at] = program,
        Err(at) => programs.insert(at, program),
    }
}

fn text(payload: &Value, name: &str) -> Option<String> {
    payload.get(name)?.as_str().map(str::to_owned)
}

fn exit_code(payload: &Value) -> Option<i64> {
    payload.get("exit_code")?.as_i64()
}

fn field<T: for<'de> Deserialize<'de>>(payload: &Value, name: &str) -> Option<T> {
    T::deserialize(payload.get(name)?).ok()
}

/// How a terminal's program and its children run now.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Processes {
    pub child: Option<Process>,
    pub foreground: Option<Process>,
    /// Between `foreground` and `child`, nearest first.
    #[serde(default, deserialize_with = "or_default")]
    pub ancestors: Vec<Process>,
    pub home: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_late_answer_does_not_hide_a_newer_event() {
        let mut tracked = Tracked::default();
        assert!(tracked.event("title_changed", 7, &json!({"title": "new"})));
        tracked.read(Part::Title, 5, &json!({"title": "old"}));
        assert_eq!(tracked.status.title, "new");
        tracked.read(Part::Title, 7, &json!({"title": "newer"}));
        assert_eq!(tracked.status.title, "newer");
    }

    #[test]
    fn program_records_are_replaced_by_id_and_removed() {
        let mut tracked = Tracked::default();
        let mut report = |id: &str, state: &str| {
            let record = json!({"id": id, "state": state});
            tracked.event("program_status_changed", 1, &json!({ "record": record }));
        };
        report("build", "working");
        report("", "blocked");
        report("build", "done");
        let programs = &tracked.status.programs;
        assert_eq!(programs.len(), 2);
        assert_eq!(programs[0].state, ProgramState::Blocked);
        assert_eq!(programs[1].state, ProgramState::Done);

        tracked.event("program_status_removed", 2, &json!({"ids": [""]}));
        assert_eq!(tracked.status.programs.len(), 1);
    }

    #[test]
    fn programs_are_known_once_they_are_read() {
        let mut tracked = Tracked::default();
        tracked.read(Part::Title, 1, &json!({"title": "make"}));
        assert!(!tracked.status.knows_programs);
        let record = json!({"record": {"id": "", "state": "done"}});
        tracked.event("program_status_changed", 3, &record);
        // Older than the event, but there is nothing left to wait for.
        tracked.read(Part::Programs, 2, &json!({"records": []}));
        assert!(tracked.status.knows_programs);
        assert_eq!(tracked.status.programs.len(), 1);
        tracked.reconnected();
        assert!(tracked.status.knows_programs);
    }

    #[test]
    fn a_report_has_its_time() {
        let read = |time: Value| {
            let record = json!({"state": "done", "updated_at": time});
            Program::deserialize(&record).unwrap().updated_at
        };
        let second = std::time::Duration::from_secs(1);
        let time = read(json!("1970-01-01T00:00:01Z"));
        assert_eq!(time, Some(SystemTime::UNIX_EPOCH + second));
        assert_eq!(read(json!("yesterday")), None);
        assert_eq!(read(Value::Null), None);
    }

    #[test]
    fn a_removed_progress_bar_goes_away() {
        let mut tracked = Tracked::default();
        tracked.event(
            "progress_report",
            1,
            &json!({"state": "set", "progress": 42}),
        );
        assert_eq!(tracked.status.progress.as_ref().unwrap().progress, Some(42));
        tracked.event("progress_report", 2, &json!({"state": "remove"}));
        assert_eq!(tracked.status.progress, None);
    }

    #[test]
    fn a_process_is_named_by_its_script_first() {
        let process = json!({"foreground": {
            "pid": 1, "name": "node", "argv0": "node", "script": "/bin/tool",
        }});
        let mut tracked = Tracked::default();
        tracked.read(Part::Process, 0, &process);
        assert_eq!(tracked.status.process.unwrap().label(), "/bin/tool");
    }
}
