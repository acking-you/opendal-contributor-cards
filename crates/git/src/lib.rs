//! Facts from a clone of the repository, through the `git` command line. A
//! blobless clone (`git clone --filter=blob:none --no-checkout`) is enough:
//! nothing here reads a file's contents.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use cards_source::{GraphCommit, RepoFacts, Tag};

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("no clone of the repository at {path}")]
    NotARepo { path: PathBuf },
    #[error("could not run git")]
    Spawn(#[source] std::io::Error),
    #[error("`git {args}` failed ({status}): {stderr}")]
    Failed {
        args: String,
        status: ExitStatus,
        stderr: String,
    },
    #[error("`git {args}` printed something unexpected: {line:?}")]
    Parse { args: String, line: String },
}

/// How much of a failing command's stderr an error keeps.
const STDERR_KEEP: usize = 2048;

struct Git<'a> {
    repo: &'a Path,
}

impl Git<'_> {
    fn run(&self, args: &[&str]) -> Result<String, GitError> {
        let out = Command::new("git")
            .arg("-C")
            .arg(self.repo)
            .args(args)
            .stdin(Stdio::null())
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_PAGER", "cat")
            .output()
            .map_err(GitError::Spawn)?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let cut = stderr
                .char_indices()
                .rev()
                .nth(STDERR_KEEP)
                .map_or(0, |(i, _)| i);
            return Err(GitError::Failed {
                args: args.join(" "),
                status: out.status,
                stderr: stderr.get(cut..).unwrap_or_default().trim().to_owned(),
            });
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// Reads the tags `wanted` keeps, every commit reachable from them or from
/// `HEAD` (with parents), the default branch in order, and full subjects.
pub fn read(repo: &Path, wanted: impl Fn(&str) -> bool) -> Result<RepoFacts, GitError> {
    if !repo.join(".git").exists() && !repo.join("HEAD").exists() {
        return Err(GitError::NotARepo {
            path: repo.to_owned(),
        });
    }
    let git = Git { repo };

    // tags: name, date, and the commit each points at (peeled through an
    // annotated tag's object)
    let args = [
        "for-each-ref",
        "--format=%(refname:lstrip=2)%00%(creatordate:unix)%00%(objecttype)%00%(objectname)%00%(*objecttype)%00%(*objectname)",
        "refs/tags",
    ];
    let mut tags = Vec::new();
    for line in git.run(&args)?.lines().filter(|l| !l.is_empty()) {
        let parse = || GitError::Parse {
            args: args.join(" "),
            line: line.to_owned(),
        };
        let mut f = line.split('\0');
        let (Some(name), Some(at), Some(kind), Some(oid), Some(peeled_kind), Some(peeled)) =
            (f.next(), f.next(), f.next(), f.next(), f.next(), f.next())
        else {
            return Err(parse());
        };
        if !wanted(name) {
            continue;
        }
        let commit = match (kind, peeled_kind) {
            ("commit", _) => oid,
            ("tag", "commit") => peeled,
            // a tag of a tree, a blob or another tag: not a release
            _ => continue,
        };
        let at = at.parse().map_err(|_| parse())?;
        tags.push(Tag {
            name: name.to_owned(),
            at,
            commit: commit.to_owned(),
        });
    }

    // the graph behind the tags and HEAD, in one walk
    let mut args = vec!["rev-list", "--parents", "HEAD"];
    args.extend(tags.iter().map(|t| t.commit.as_str()));
    let mut graph = Vec::new();
    for line in git.run(&args)?.lines().filter(|l| !l.is_empty()) {
        let mut f = line.split(' ');
        let Some(oid) = f.next() else { continue };
        graph.push(GraphCommit {
            oid: oid.to_owned(),
            parents: f.map(str::to_owned).collect(),
        });
    }

    let head = git
        .run(&["rev-list", "--reverse", "HEAD"])?
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();

    let mut subjects = HashMap::new();
    for line in git.run(&["log", "--format=%H%x00%s", "HEAD"])?.lines() {
        if let Some((oid, subject)) = line.split_once('\0') {
            subjects.insert(oid.to_owned(), subject.to_owned());
        }
    }

    Ok(RepoFacts {
        tags,
        graph,
        head,
        subjects,
    })
}
