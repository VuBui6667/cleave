//! Containers, seen from inside their machine: how they are stopped, what
//! Docker is told of them, and what is left where they no longer live.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, chroot, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

/// Where a container says that it lives elsewhere.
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
    pub volumes: Vec<PathBuf>,
}

impl Container {
    /// Whether it is still the one that was found, neither ended nor started
    /// anew.
    pub fn is_there(&self) -> bool {
        fs::read_to_string(format!("/proc/{}/cgroup", self.process))
            .is_ok_and(|group| group.contains(&self.id))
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
    /// second time on what it left behind: neither itself nor a new one on its
    /// volumes. Whoever tries is told where it is.
    pub fn leave_behind(&self, text: &str) -> Result<()> {
        for volume in &self.volumes {
            set_aside(volume, text)
                .with_context(|| format!("the volume {} of {}", volume.display(), self.name))?;
        }
        if !self.is_there() {
            return Ok(());
        }
        let own = File::open("/proc/self/exe")?;
        let mounts = fs::read_to_string(format!("/proc/{}/mountinfo", self.process))?;
        let mounts = mounts.lines().filter_map(|line| line.split(' ').nth(4));
        let mounts: Vec<&str> = mounts.filter(|at| *at != "/").collect();
        within(self.process, || {
            stand_in(own, &self.programs, &mounts, text)
        })
        .with_context(|| format!("the program of {}", self.name))
    }
}

/// Runs something on a thread whose files are those of a process.
fn within<T: Send>(process: u32, work: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    thread::scope(|scope| {
        let there = scope.spawn(|| {
            // SAFETY: from here on this thread has a root of its own.
            if unsafe { libc::unshare(libc::CLONE_FS) } != 0 {
                return Err(io::Error::last_os_error().into());
            }
            chroot(format!("/proc/{process}/root"))?;
            std::env::set_current_dir("/")?;
            work()
        });
        there.join().expect("no panic")
    })
}

/// Puts this very program in the place of the one that Docker starts, in the
/// container's own files and never in what is mounted there.
fn stand_in(mut own: File, programs: &[PathBuf], mounts: &[&str], text: &str) -> Result<()> {
    if fs::exists(LEFT)? {
        return Ok(()); // and it says so already
    }
    let program = programs.iter().find(|path| {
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
    fs::write(LEFT, format!("{text}\n"))?;
    Ok(fs::rename(new, place)?)
}

/// Gives a volume's data another name, and puts a link to nowhere in its place:
/// Docker starts nothing on it.
fn set_aside(volume: &Path, text: &str) -> Result<()> {
    let is = fs::symlink_metadata(volume);
    if !is.is_ok_and(|is| is.is_dir()) {
        return Ok(()); // it has been done
    }
    let mut name = volume.file_name().context("no name")?.to_owned();
    name.push(".left");
    fs::rename(volume, volume.with_file_name(&name))?;
    let name = name.to_string_lossy();
    symlink(format!("/{text} Its data until then: {name}"), volume)?;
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

/// Sends SIGSTOP to every process of a cgroup and of those in it.
pub fn stop_all(group: &Path) -> Result<()> {
    for process in unless_gone(fs::read_to_string(group.join("cgroup.procs")))?.lines() {
        // SAFETY: kill has no conditions.
        unsafe { libc::kill(process.parse()?, libc::SIGSTOP) };
    }
    let within = fs::read_dir(group).into_iter().flatten().flatten();
    for entry in within.filter(|entry| entry.path().is_dir()) {
        stop_all(&entry.path())?;
    }
    Ok(())
}
