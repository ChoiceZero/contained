//! Finds running apps through the system, because Contained may not be the one that started them.
use std::borrow::Cow;
use std::fs;
use std::path::{Component, Path, PathBuf};

use walkdir::WalkDir;

/// One running program. Only filled in on Linux.
pub struct Process {
    pub group: u32,
    /// The program, and the script when an interpreter runs one.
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
    let arguments: Vec<_> = command
        .split(|byte| *byte == 0)
        .map(String::from_utf8_lossy)
        .collect();
    let mut files = files_run(&arguments, &cwd);
    files.extend(fs::read_link(proc.join("exe")));
    Some(Process { group, files })
}

/// The files a command line runs: the program if it is a path, and the script for an interpreter.
/// A script counts even when it is gone, because an app can be renamed or deleted while it runs.
fn files_run(arguments: &[Cow<str>], cwd: &Path) -> Vec<PathBuf> {
    let Some((program, arguments)) = arguments.split_first() else {
        return Vec::new();
    };
    let mut files = Vec::new();
    // A bare name like `sh` was found through PATH, not in the current folder.
    if program.contains('/') && cwd.join(&**program).is_file() {
        files.push(resolve(cwd, program));
    }
    let name = program.rsplit('/').next().unwrap_or_default();
    let name = name.trim_start_matches('-');
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    // Option letters that run code or a module instead of a script, and letters whose value can
    // follow in the same argument, as in `ruby -rdate`.
    let (inline, valued) = match name {
        "sh" | "bash" | "dash" | "ash" | "zsh" | "ksh" | "fish" => ("c", "oOC"),
        "python" | "pypy" => ("cm", "WXQ"),
        "perl" => ("e", "MmIiFxD:"),
        "ruby" => ("e", "rIEFxKCWi"),
        "lua" => ("e", "l"),
        "node" | "nodejs" => ("ep", "rC"),
        "php" => ("r", "dczftS"),
        "java" | "mono" | "wine" => ("", ""),
        _ => return files,
    };
    let mut scripts: Vec<&str> = Vec::new();
    for argument in arguments.iter().filter(|argument| !argument.is_empty()) {
        if argument.starts_with('-') {
            let decisive = argument
                .chars()
                .find(|&letter| inline.contains(letter) || valued.contains(letter));
            let runs_code = decisive.is_some_and(|letter| inline.contains(letter));
            if !argument.starts_with("--") && runs_code {
                // What came before were option values, unless a full path says otherwise.
                scripts.retain(|script| script.starts_with('/'));
                break;
            }
            continue;
        }
        // Options can take a value first, as in `python -X dev app.py`. The script is a file.
        scripts.push(argument);
        if cwd.join(&**argument).is_file() {
            break;
        }
    }
    files.extend(scripts.into_iter().map(|script| resolve(cwd, script)));
    files
}

/// The path without `..`, so that `app/../other` is not in `app`. Works for deleted files too.
fn resolve(cwd: &Path, path: &str) -> PathBuf {
    let mut resolved = PathBuf::new();
    for part in cwd.join(path).components() {
        if part == Component::ParentDir {
            resolved.pop();
        } else {
            resolved.push(part);
        }
    }
    resolved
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
    WalkDir::new(folder)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.into_path())
        .filter(|file| {
            file.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        })
        .any(|file| {
            fs::OpenOptions::new()
                .write(true)
                .open(file)
                .is_err_and(|err| err.raw_os_error() == Some(32))
        })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn only_programs_and_scripts_count() {
        let tmp = tempfile::TempDir::new().unwrap();
        let app = tmp.path().join("app");
        fs::create_dir_all(&app).unwrap();
        for file in ["run.sh", "app.log", "sh", "../other.sh"] {
            fs::write(app.join(file), "").unwrap();
        }
        let script = app.join("run.sh").to_string_lossy().into_owned();
        let log = app.join("app.log").to_string_lossy().into_owned();
        let gone = app.join("gone.sh").to_string_lossy().into_owned();
        let runs = |line: &[&str]| {
            let line: Vec<Cow<str>> = line.iter().map(|part| Cow::from(*part)).collect();
            let files = files_run(&line, &app);
            uses_folder(&[Process { group: 1, files }], &app)
        };
        assert!(runs(&["./run.sh"]) && runs(&[&script]));
        assert!(runs(&["/bin/sh", &script]) && runs(&["/bin/sh", "-e", "run.sh"]));
        assert!(runs(&["python3.12", "-X", "dev", &script]));
        assert!(runs(&["/usr/bin/pypy3", &script]) && runs(&["sh", &gone, "-c"]));
        assert!(runs(&["/bin/sh", &gone]) && runs(&["/bin/sh", &gone, "/bin/sh"]));

        assert!(!runs(&["sh"]) && !runs(&["-bash"]) && !runs(&[""]) && !runs(&[]));
        for line in [
            ["php", "-ddisplay_errors=stderr"],
            ["ruby", "-rdate"],
            ["perl", "-Mfeature"],
            ["perl", "-d:Trace"],
            ["python3", "-Wignore::a.b.c"],
        ] {
            assert!(runs(&[line[0], line[1], &script]), "{line:?}");
        }
        assert!(runs(&["php", "-d", "display_errors=stderr", &script]));
        assert!(!runs(&["perl", "-wne", "print"]) && !runs(&["python3", "-Bc", "pass"]));

        assert!(!runs(&["../other.sh"]) && !runs(&["/bin/sh", "../other.sh"]));
        assert!(!runs(&["/bin/sh", "../gone.sh"]) && runs(&["/bin/sh", "../app/gone.sh"]));
        assert!(!runs(&["tail", "-f", &log]) && !runs(&["/usr/bin/vim", &script]));
        assert!(!runs(&["/bin/sh", "/bin/sh", &log]));
        assert!(!runs(&["python3", "-W", "ignore", "-c", "import time"]));
        assert!(!runs(&["bash", "-ce", "sleep 9; :"]) && !runs(&["node", "-p", "1"]));
        assert!(!runs(&["php", "-r", "sleep(9);"]));
        assert!(!runs(&["sh", "-c", "sleep 9"]) && !runs(&["python3", "-m", "http.server"]));
    }
}
