//! What a program uses, from `/proc`.

use std::path::Path;
use std::time::Duration;

/// Linux counts the time of the processor in hundredths of a second for every program.
const TICK: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Process {
    /// The time that the processor worked for it, since its start.
    pub worked: Duration,
    /// In bytes, what it shares with others included.
    pub memory: u64,
}

impl Process {
    /// `None` when the program has ended, or is not of the user.
    pub fn read(pid: u32) -> Option<Self> {
        let folder = Path::new("/proc").join(pid.to_string());
        let stat = std::fs::read_to_string(folder.join("stat")).ok()?;
        let status = std::fs::read_to_string(folder.join("status")).ok()?;
        Some(Self {
            worked: worked(&stat)?,
            memory: memory(&status)?,
        })
    }
}

fn worked(stat: &str) -> Option<Duration> {
    // The name of the program can have spaces and parentheses.
    let (_, after) = stat.rsplit_once(')')?;
    let mut numbers = after.split_whitespace().skip(11);
    let user: u32 = numbers.next()?.parse().ok()?;
    let system: u32 = numbers.next()?.parse().ok()?;
    Some(TICK * (user + system))
}

fn memory(status: &str) -> Option<u64> {
    let mut lines = status.lines();
    let value = lines.find_map(|line| line.strip_prefix("VmRSS:"))?;
    let kilobytes: u64 = value.trim().strip_suffix(" kB")?.parse().ok()?;
    Some(kilobytes * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_figures_of_a_program_are_read() {
        let stat = "42 (a (b) c) S 1 42 42 0 -1 4194560 1 2 3 4 150 50 0 0 20 0 9 0 100 200 300";
        assert_eq!(worked(stat), Some(Duration::from_secs(2)));
        assert_eq!(memory("Name:\ta\nVmRSS:\t  20 kB\n"), Some(20 * 1024));
        assert!(Process::read(std::process::id()).is_some());
        assert_eq!(Process::read(u32::MAX), None);
    }
}
