//! The files that have been written since some moment, seen from inside a machine: what a server
//! writes and closes again is not among those that it has open.

use std::collections::{BTreeSet, HashSet};
use std::env;
use std::fmt;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

/// What the system notes of itself, what is only there for a while, and what Virtax's init and
/// this program write: each machine has its own in any case. And what is only kept so that it need
/// not be made again.
const OF_ITSELF: [&str; 13] = [
    "/dev/",
    "/etc/.resolv.conf.virtax",
    "/etc/hostname",
    "/etc/hosts",
    "/etc/resolv.conf",
    "/proc/",
    "/run/",
    "/sys/",
    "/tmp/",
    "/var/cache/",
    "/var/lib/cleave/arp_announce",
    "/var/lib/cleave/split-",
    "/var/log/",
];
/// Where Python keeps what it has made of a program, beside that.
const OF_PYTHON: &str = "/__pycache__";
/// So many of them are named.
const TO_NAME: usize = 4;

/// Files, some of them by name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Written {
    pub many: usize,
    pub some: Vec<String>,
}

impl fmt::Display for Written {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}", self.some.join(", "))?;
        match self.many.saturating_sub(self.some.len()) {
            0 => Ok(()),
            more => write!(out, " and {more} more"),
        }
    }
}

impl Written {
    fn of(all: BTreeSet<String>) -> Self {
        Self {
            many: all.len(),
            some: all.into_iter().take(TO_NAME).collect(),
        }
    }

    /// Those on the disks of this machine that have been written, renamed or made since a file
    /// was, without these. That one has been deleted is not seen.
    pub fn since(mark: &Path, but: &[String], within: Duration) -> Result<Self> {
        let until = Instant::now() + within;
        let when = |is: &fs::Metadata| (is.ctime(), is.ctime_nsec());
        let begun = fs::metadata(mark).with_context(|| format!("looking at {}", mark.display()))?;
        let (begun, mut disks, mut all) = (when(&begun), HashSet::new(), BTreeSet::new());
        for root in roots() {
            let Some(disk) = fs::metadata(&root).ok().map(|is| is.dev()) else {
                continue; // it is not there any more
            };
            let mut left = vec![root];
            if !disks.insert(disk) {
                continue;
            }
            while let Some(place) = left.pop() {
                ensure!(
                    Instant::now() < until,
                    "it has too many files to look at all of them within {} s",
                    within.as_secs()
                );
                for one in fs::read_dir(place).into_iter().flatten().flatten() {
                    let (path, Ok(is)) = (one.path(), one.metadata()) else {
                        continue; // it has gone meanwhile
                    };
                    let name = path.to_string_lossy();
                    if is.dev() != disk || is_of_itself(&name) {
                        continue;
                    }
                    if is.is_dir() {
                        left.push(path);
                    } else if (is.is_file() || is.is_symlink())
                        && when(&is) > begun
                        && !but.iter().any(|one| *one == name)
                    {
                        all.insert(name.into_owned());
                    }
                }
            }
        }
        Ok(Self::of(all))
    }
}

fn is_of_itself(name: &str) -> bool {
    let place = name.rsplit_once('/').map_or("", |(place, _)| place);
    place.ends_with(OF_PYTHON)
        || OF_ITSELF.iter().any(|of| match of.strip_suffix('/') {
            Some(place) => name == place || name.starts_with(of),
            None => name.starts_with(of),
        })
}

/// Where the disks are, the first one first.
fn roots() -> Vec<PathBuf> {
    // In the tests a machine has no disk of its own.
    if let Some(root) = env::var_os("CLEAVE_DISK") {
        return vec![root.into()];
    }
    let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mut all = vec![PathBuf::from("/")];
    all.extend(on_disks(&mounts).map(PathBuf::from));
    all
}

/// Where something is mounted that is on a disk.
fn on_disks(mounts: &str) -> impl Iterator<Item = &str> {
    mounts.lines().filter_map(|line| {
        let (here, what) = line.split_once(" - ")?;
        let is_disk = what.split(' ').nth(1)?.starts_with("/dev/");
        let at = here.split(' ').nth(4)?;
        is_disk.then_some(at)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_machine_keeps_of_itself_is_not_meant() {
        for name in [
            "/etc/hosts",
            "/var/log/nginx/access.log",
            "/var/log",
            "/tmp/a",
            "/var/cache/nginx/a",
            "/var/lib/cleave/split-17/cleave",
            "/usr/lib/python3/__pycache__/idna.cpython-315.pyc",
        ] {
            assert!(is_of_itself(name), "{name}");
        }
        for name in [
            "/var/logs/a",
            "/srv/tmp/a",
            "/etc/passwd",
            "/var/lib/cleave/a",
            "/srv/my__pycache__/a",
        ] {
            assert!(!is_of_itself(name), "{name}");
        }
    }

    #[test]
    fn disks_are_where_they_are_mounted() {
        let mounts = "\
22 1 254:0 / / rw,relatime shared:1 - ext4 /dev/root rw
23 22 0:5 / /proc rw,nosuid - proc proc rw
24 22 0:22 / /tmp rw - tmpfs tmpfs rw
25 22 254:16 / /data rw,relatime shared:4 - ext4 /dev/vdb rw
";
        let all: Vec<&str> = on_disks(mounts).collect();
        assert_eq!(all, ["/", "/data"]);
    }

    #[test]
    fn some_are_named() {
        let all = |many: usize| Written::of((0..many).map(|one| format!("/{one}")).collect());
        assert_eq!(all(2).to_string(), "/0, /1");
        assert_eq!(all(6).to_string(), "/0, /1, /2, /3 and 2 more");
    }
}
