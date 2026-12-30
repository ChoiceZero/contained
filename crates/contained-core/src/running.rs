//! Finds running apps through the system, because Contained may not be the one that started them.
use std::fs;
use std::path::{Path, PathBuf};

use crate::util::list_files;

/// One running program. Only filled in on Linux.
pub struct Process {
    pub group: u32,
    /// The program and the first file it was given, which is the script when a shell runs one.
    files: Vec<PathBuf>,
}

pub fn processes() -> Vec<Process> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| read(&entry.ok()?.path()))
        .collect()
}

fn read(proc: &Path) -> Option<Process> {
    // "pid (name) state parent group ...", and the name may contain anything.
    let stat = fs::read_to_string(proc.join("stat")).ok()?;
    let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
    if fields.next()? == "Z" {
        return None;
    }
    let group = fields.nth(1)?.parse().ok()?;
    let cwd = fs::read_link(proc.join("cwd")).unwrap_or_default();
    let command = fs::read(proc.join("cmdline")).unwrap_or_default();
    let mut arguments = command
        .split(|byte| *byte == 0)
        .map(|part| String::from_utf8_lossy(part).into_owned());
    let mut files = Vec::from_iter(arguments.next().map(|program| cwd.join(program)));
    files.extend(
        arguments
            .filter(|argument| !argument.is_empty() && !argument.starts_with('-'))
            .map(|argument| cwd.join(argument))
            .find(|path| path.is_file()),
    );
    // A bare name like `sh` was found through PATH, not in the current folder.
    files.retain(|path| path.is_file());
    files.extend(fs::read_link(proc.join("exe")));
    Some(Process { group, files })
}

/// Whether a program from `folder` runs.
///
/// shortcut: misses a system program that a script left behind in an earlier session. Store
/// process groups on disk if that ever loses data.
pub fn uses_folder(processes: &[Process], folder: &Path) -> bool {
    let real = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    processes
        .iter()
        .flat_map(|process| &process.files)
        .any(|file| file.starts_with(folder) || file.starts_with(&real))
        || (cfg!(windows) && has_locked_program(folder))
}

/// Windows refuses to open a program for writing while it runs (ERROR_SHARING_VIOLATION).
fn has_locked_program(folder: &Path) -> bool {
    list_files(folder)
        .iter()
        .filter(|file| file.to_lowercase().ends_with(".exe"))
        .any(|file| {
            fs::OpenOptions::new()
                .write(true)
                .open(folder.join(file))
                .is_err_and(|err| err.raw_os_error() == Some(32))
        })
}
