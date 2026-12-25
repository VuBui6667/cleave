//! Containers, seen from inside their machine: how they are stopped, what
//! Docker is told of them, and what is left where they no longer live.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::net::Ipv4Addr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, chroot};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::relay::{Door, Task};
use crate::sockets;

/// Where a container says that it lives elsewhere, and what this program is to
/// do in its place.
pub const LEFT: &str = "/.cleave";

#[derive(Serialize, Deserialize, Clone)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub process: u32,
    /// Its restart policy.
    pub policy: String,
    /// Where in it the program may be that Docker starts: the first that is
    /// there.
    pub programs: Vec<PathBuf>,
    /// Docker's volumes that only it uses, and those that go where it goes.
    pub volumes: Vec<Volume>,
    /// Its address on the network of those that leave, if it is there.
    pub address: Option<Ipv4Addr>,
    /// Whose name leads to its network: its own, unless it shares another's.
    pub known_as: String,
    /// The ports of which Docker knows that it may listen there.
    pub ports: Vec<u16>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Volume {
    /// Where the machine has it.
    pub source: PathBuf,
    /// Where the container has it.
    pub at: PathBuf,
}

impl Container {
    /// Whether it is still the one that was found, neither ended nor started
    /// anew.
    pub fn is_there(&self) -> bool {
        fs::read_to_string(format!("/proc/{}/cgroup", self.process))
            .is_ok_and(|group| group.contains(&self.id))
    }

    /// Where it says that it is, if only a stand-in is here.
    pub fn lives_elsewhere(&self) -> Option<String> {
        let task = fs::read(format!("/proc/{}/root{LEFT}", self.process)).ok()?;
        match serde_json::from_slice(&task).ok()? {
            Task::StandIn { text, .. } => Some(text),
            Task::Door { .. } => Some(format!("{} is Cleave's own", self.name)),
        }
    }

    /// Its cgroup: as far down its first process's path as its name goes.
    pub fn group(&self) -> Result<PathBuf> {
        let mounts = fs::read_to_string("/proc/mounts")?;
        let all = mounts.lines().find_map(|line| {
            let words: Vec<_> = line.split(' ').collect();
            (words.get(2) == Some(&"cgroup2")).then(|| words[1])
        });
        let root = Path::new(all.context("the machine has no cgroups of the second kind")?);
        let all = fs::read_to_string(format!("/proc/{}/cgroup", self.process))?;
        let path = all
            .lines()
            .find_map(|line| line.strip_prefix("0::"))
            .context("no cgroup")?;
        let named = Path::new(path)
            .ancestors()
            .filter(|at| {
                at.file_name()
                    .is_some_and(|name| name.to_string_lossy().contains(&self.id))
            })
            .last()
            .with_context(|| format!("container {} is in the cgroup {path}", self.name))?;
        let group = root.join(named.strip_prefix("/")?);
        ensure!(
            group.join("cgroup.freeze").exists(),
            "no way to stop the container {}",
            self.name
        );
        Ok(group)
    }

    /// It lives elsewhere, and here only its name does. Nothing may start it a
    /// second time on what it left behind: neither itself, whose program gives
    /// way to the stand-in, nor a new one on its volumes. Whoever tries is told
    /// where it is. Gives whether the stand-in is there.
    pub fn leave_behind(&self, text: &str, door: &Door) -> Result<bool> {
        for Volume { source, .. } in &self.volumes {
            set_aside(source, text)
                .with_context(|| format!("the volume {} of {}", source.display(), self.name))?;
        }
        if !self.is_there() {
            return Ok(false);
        }
        let mut listens = sockets::listens(&processes(&self.group()?)?);
        let known: BTreeSet<_> = listens.ports.iter().chain(&self.ports).copied().collect();
        listens.ports = known.into_iter().collect();
        let task = Task::StandIn {
            text: text.to_owned(),
            name: self.known_as.clone(),
            listens,
            doors: vec![door.clone()],
        };
        self.stand_in(&serde_json::to_string(&task)?, door)
            .with_context(|| format!("the program of {}", self.name))?;
        Ok(true)
    }

    /// Puts this very program in the place of the one that Docker starts, in
    /// the container's own files and never in what is mounted there.
    fn stand_in(&self, task: &str, door: &Door) -> Result<()> {
        let mut own = File::open("/proc/self/exe")?;
        let mounts = fs::read_to_string(format!("/proc/{}/mountinfo", self.process))?;
        let mounts = mounts.lines().filter_map(|line| line.split(' ').nth(4));
        let mounts: Vec<&str> = mounts.filter(|at| *at != "/").collect();
        let root = PathBuf::from(format!("/proc/{}/root", self.process));
        let place = within(&root, || {
            if fs::exists(LEFT)? {
                // It says so already. If it had left before, and only the rest
                // of its machine goes on elsewhere, there are two ways to it.
                let mut task = serde_json::from_slice(&fs::read(LEFT)?)?;
                if let Task::StandIn { doors, .. } = &mut task
                    && !doors.contains(door)
                {
                    doors.push(door.clone());
                    let new = format!("{LEFT}-new");
                    fs::write(&new, serde_json::to_vec(&task)?)?;
                    fs::rename(new, LEFT)?;
                }
                return Ok(None);
            }
            let program = self.programs.iter().find(|path| {
                path.metadata()
                    .is_ok_and(|file| file.is_file() && file.permissions().mode() & 0o111 != 0)
            });
            let program = program.context("it is not found")?;
            let (directory, name) = program.parent().zip(program.file_name()).context("none")?;
            let place = directory.canonicalize()?.join(name);
            ensure!(
                !mounts.iter().any(|at| place.starts_with(at)),
                "{} is not in the container's own files",
                place.display()
            );
            Ok(Some(place))
        })?;
        let Some(place) = place else {
            return Ok(());
        };
        for Volume { at, .. } in &self.volumes {
            let mut inner = mounts.iter().filter(|one| Path::new(one) != at);
            ensure!(
                !inner.any(|one| Path::new(one).starts_with(at)),
                "something is mounted in its volume, at {}",
                at.display()
            );
        }
        // What the volume's place is now, a file, is only to be mounted on one.
        let files = own_files(self.process)?;
        let files = PathBuf::from(format!("/proc/self/fd/{}", files.as_raw_fd()));
        within(&files, || {
            for Volume { at, .. } in &self.volumes {
                if fs::symlink_metadata(at).is_ok_and(|at| at.is_dir()) {
                    fs::remove_dir_all(at)?;
                }
                File::create(at)?;
            }
            let new = place.with_file_name(".cleave-new");
            let mut options = OpenOptions::new();
            let mut file = options
                .create(true)
                .write(true)
                .truncate(true)
                .mode(0o755)
                .open(&new)?;
            io::copy(&mut own, &mut file)?;
            file.set_permissions(fs::Permissions::from_mode(0o755))?;
            fs::write(LEFT, task)?;
            Ok(fs::rename(new, &place)?)
        })
    }
}

/// Runs something on a thread that sees only what is in there.
fn within<T: Send>(root: &Path, work: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    // In another thread /proc/self/fd is the same.
    apart(|| {
        chroot(root)?;
        std::env::set_current_dir("/")?;
        work()
    })
}

/// Runs something on a thread that has a root and a directory of its own.
fn apart<T: Send>(work: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    thread::scope(|scope| {
        let there = scope.spawn(|| {
            // SAFETY: from here on this thread shares neither with others.
            if unsafe { libc::unshare(libc::CLONE_FS) } != 0 {
                return Err(io::Error::last_os_error().into());
            }
            work()
        });
        there.join().expect("no panic")
    })
}

/// The files of a container, without what is mounted among them: also those
/// that a volume covers.
fn own_files(process: u32) -> Result<OwnedFd> {
    let mounts = File::open(format!("/proc/{process}/ns/mnt"))?;
    apart(|| {
        // SAFETY: an open descriptor; only this thread goes there.
        if unsafe { libc::setns(mounts.as_raw_fd(), libc::CLONE_NEWNS) } != 0 {
            return Err(io::Error::last_os_error().into());
        }
        let flags = libc::OPEN_TREE_CLONE | libc::OPEN_TREE_CLOEXEC;
        // SAFETY: a path that ends, and a descriptor of our own.
        let files =
            unsafe { libc::syscall(libc::SYS_open_tree, libc::AT_FDCWD, c"/".as_ptr(), flags) };
        match i32::try_from(files) {
            // SAFETY: as above.
            Ok(files) if files >= 0 => Ok(unsafe { OwnedFd::from_raw_fd(files) }),
            _ => Err(io::Error::last_os_error().into()),
        }
    })
}

/// Gives a volume's data another name, and puts a file in its place, which says
/// where it is. Docker mounts no file where a program has a directory: only the
/// stand-in starts on it.
fn set_aside(volume: &Path, text: &str) -> Result<()> {
    let mut name = volume.file_name().context("no name")?.to_owned();
    name.push(".left");
    if fs::symlink_metadata(volume).is_ok_and(|is| is.is_dir()) {
        fs::rename(volume, volume.with_file_name(&name))?;
    }
    if !fs::exists(volume)? {
        let name = name.to_string_lossy();
        fs::write(volume, format!("{text} Its data until then: {name}\n"))?;
    }
    Ok(())
}

/// Tells Docker something of containers. Whoever has ended needs nothing.
pub fn docker(words: &[&str], containers: &[Container]) -> Result<()> {
    if containers.is_empty() {
        return Ok(());
    }
    let output = Command::new("docker")
        .args(words)
        .args(containers.iter().map(|one| &one.id))
        .output()?;
    let said = String::from_utf8_lossy(&output.stderr);
    let fine = ["No such container", "is already paused", "is not running"];
    let mut bad = said
        .lines()
        .filter(|line| !fine.iter().any(|fine| line.contains(fine)));
    ensure!(
        output.status.success() || (!said.is_empty() && bad.next().is_none()),
        "docker {}: {}",
        words.join(" "),
        said.trim()
    );
    Ok(())
}

/// Should the machine start again while some are away, Docker must not start
/// them beside the others: until it is over they have no policy.
pub fn policies(containers: &[Container], own: bool) -> Result<()> {
    for one in containers.iter().filter(|one| one.policy != "no") {
        let policy = if own { &one.policy } else { "no" };
        docker(
            &["update", &format!("--restart={policy}")],
            std::slice::from_ref(one),
        )?;
    }
    Ok(())
}

/// What is done to a container that has ended meanwhile is done: Docker has
/// taken its cgroup away.
fn unless_gone<T: Default>(done: io::Result<T>) -> io::Result<T> {
    match done {
        Err(error)
            if error.kind() == ErrorKind::NotFound
                || error.raw_os_error() == Some(libc::ENODEV) =>
        {
            Ok(T::default())
        }
        done => done,
    }
}

/// Stops the processes of these cgroups, or lets them go on: all that it can,
/// and then says what it could not.
pub fn freeze(groups: &[PathBuf], still: bool) -> Result<()> {
    let mut all = Ok(());
    for group in groups {
        let file = group.join("cgroup.freeze");
        let done = unless_gone(fs::write(&file, if still { "1" } else { "0" }));
        all = all.and(done.with_context(|| format!("{}", file.display())));
    }
    all
}

pub fn all_still(groups: &[PathBuf]) -> Result<bool> {
    for group in groups {
        let events = unless_gone(fs::read_to_string(group.join("cgroup.events")))?;
        if events.lines().any(|line| line == "frozen 0") {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Every process of a cgroup and of those in it.
pub fn processes(group: &Path) -> Result<Vec<u32>> {
    let all = unless_gone(fs::read_to_string(group.join("cgroup.procs")))?;
    let mut all: Vec<_> = all.lines().map(str::parse).collect::<Result<_, _>>()?;
    let within = fs::read_dir(group).into_iter().flatten().flatten();
    for entry in within.filter(|entry| entry.path().is_dir()) {
        all.extend(processes(&entry.path())?);
    }
    Ok(all)
}

/// Sends SIGSTOP to all of them.
pub fn stop_all(group: &Path) -> Result<()> {
    for process in processes(group)? {
        // SAFETY: kill has no conditions.
        unsafe { libc::kill(process.cast_signed(), libc::SIGSTOP) };
    }
    Ok(())
}
