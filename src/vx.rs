//! Virtax, by its own command line.

use std::fs::File;
use std::io::{Read, Seek, Write};
use std::net::Ipv4Addr;
use std::os::fd::FromRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::Value;

fn command(words: &[&str]) -> Command {
    let mut command = Command::new(std::env::var_os("CLEAVE_VX").unwrap_or_else(|| "vx".into()));
    command.args(words).stdin(Stdio::null());
    // SAFETY: prctl is async-signal-safe. What a killed lift had begun must
    // not go on beside the one who cleans up after it.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
    command
}

/// Those that run now.
struct AtWork {
    all: Vec<Child>,
    is_over: bool,
}

fn at_work() -> MutexGuard<'static, AtWork> {
    static AT_WORK: Mutex<AtWork> = Mutex::new(AtWork {
        all: vec![],
        is_over: false,
    });
    AT_WORK.lock().expect("no panic")
}

/// Ends all that run, and lets none begin: there is no time left for them.
pub fn stop() {
    let mut at_work = at_work();
    at_work.is_over = true;
    for one in &mut at_work.all {
        let _ = one.kill();
    }
}

/// They may begin again.
pub fn go_on() {
    at_work().is_over = false;
}

fn output(command: &mut Command) -> Result<Output> {
    let command = command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut now = at_work();
    ensure!(!now.is_over, "there is no time left");
    let mut child = command
        .spawn()
        .context("vx does not start: it has to be in the PATH, or CLEAVE_VX to say where it is")?;
    let id = child.id();
    let (out, err) = (child.stdout.take(), child.stderr.take());
    now.all.push(child);
    drop(now);
    let (mut stdout, mut stderr) = (vec![], vec![]);
    thread::scope(|scope| {
        scope.spawn(|| err.expect("piped").read_to_end(&mut stderr));
        out.expect("piped").read_to_end(&mut stdout)
    })?;
    // It stays among them until it is over, so that it can still be ended.
    loop {
        let mut now = at_work();
        let at = now.all.iter().position(|one| one.id() == id);
        let at = at.expect("only this one takes it out");
        if now.all[at].try_wait()?.is_some() {
            return Ok(Output {
                status: now.all.swap_remove(at).wait()?,
                stdout,
                stderr,
            });
        }
        drop(now);
        thread::sleep(Duration::from_millis(1));
    }
}

pub fn bytes(words: &[&str]) -> Result<Vec<u8>> {
    let output = output(&mut command(words))?;
    if !output.status.success() {
        bail!(
            "vx {}: {}",
            words.iter().take(3).copied().collect::<Vec<_>>().join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(output.stdout)
}

/// Puts this very program into a machine, and a file beside it.
pub fn bring(machine: &str, place: &str, facts: &str) -> Result<()> {
    let script = "mkdir -p \"$0\" && printf %s \"$1\" >\"$0/facts\" && cat >\"$0/cleave\" && chmod 700 \"$0/cleave\"";
    let program = File::open("/proc/self/exe")?;
    feed(machine, program, &[script, place, facts]).context("bringing cleave into the machine")
}

/// Writes a file inside a machine.
pub fn write(machine: &str, path: &str, text: &str) -> Result<()> {
    // SAFETY: a name that ends; what comes back is a descriptor of ours, or none.
    let mut file = match unsafe { libc::memfd_create(c"cleave".as_ptr(), libc::MFD_CLOEXEC) } {
        -1 => return Err(std::io::Error::last_os_error().into()),
        // SAFETY: it is open, and nobody else's.
        file => unsafe { File::from_raw_fd(file) },
    };
    file.write_all(text.as_bytes())?;
    file.rewind()?;
    feed(machine, file, &["cat >\"$0\"", path]).with_context(|| format!("writing {path}"))
}

/// Runs a shell script inside a machine that reads something from here.
fn feed(machine: &str, what: File, script: &[&str]) -> Result<()> {
    let words = ["machine", "exec", "--no-terminal", "--input", machine];
    let mut feed = command(&[&words[..], &["--", "sh", "-c"], script].concat());
    let output = output(feed.stdin(what))?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

/// Runs this very program inside a machine, from where `bring` has put it. The
/// outer result says whether it ran there, the inner one is what it says.
pub fn ask(
    machine: &str,
    place: &str,
    patience: Duration,
    words: &[&str],
) -> Result<Result<String>> {
    let program = format!("{place}/cleave");
    let patience = format!("{}s", patience.as_secs() + 1);
    let mut all = vec!["machine", "exec", "--no-terminal", "--timeout", &patience];
    all.extend([machine, "--", &program]);
    all.extend(words);
    match run(&all) {
        Ok(answer) => Ok(Ok(answer)),
        // Those of vx itself begin with a small letter.
        Err(error) => match error.to_string().split_once("Error: ") {
            Some((_, said)) => Ok(Err(anyhow!("{said}"))),
            None => Err(error),
        },
    }
}

pub fn run(words: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&bytes(words)?).trim().to_owned())
}

pub fn json(words: &[&str]) -> Result<Value> {
    let mut all = words.to_vec();
    all.push("--json");
    serde_json::from_slice(&bytes(&all)?).context("vx answered something other than JSON")
}

pub fn text(value: &Value, field: &str) -> Result<String> {
    value[field]
        .as_str()
        .map(str::to_owned)
        .with_context(|| format!("vx says nothing of {field}"))
}

/// Makes something, and answers its id.
pub fn make(words: &[&str]) -> Result<String> {
    text(&json(words)?, "id")
}

/// Runs a shell script inside a machine.
pub fn inside(machine: &str, script: &str) -> Result<String> {
    run(&[
        "machine",
        "exec",
        "--no-terminal",
        machine,
        "--",
        "sh",
        "-c",
        script,
    ])
}

/// A machine, and its one net.
pub struct Machine {
    pub id: String,
    pub name: String,
    pub worker: String,
    pub net: String,
    pub network: String,
    pub address: Ipv4Addr,
}

impl Machine {
    fn read(value: &Value) -> Result<Self> {
        let devices = value["shape"]["devices"].as_array();
        let nets: Vec<_> = devices
            .context("no devices")?
            .iter()
            .filter(|device| device["kind"] == "net")
            .collect();
        let [net] = nets[..] else {
            bail!(
                "the machine has {} nets, and only one is supported",
                nets.len()
            );
        };
        Ok(Self {
            id: text(value, "id")?,
            name: value["name"].as_str().unwrap_or_default().to_owned(),
            worker: value["on"].as_str().unwrap_or_default().to_owned(),
            net: text(net, "name")?,
            network: text(net, "network")?,
            address: text(net, "address")?.parse()?,
        })
    }

    /// The running machine of that name or id.
    pub fn running(which: &str) -> Result<Self> {
        let machine = json(&["machine", "get", which]).or_else(|error| {
            match called("machine", which)?.as_slice() {
                [one] => json(&["machine", "get", one]),
                [] => Err(error),
                more => bail!(
                    "{} machines are called {which}; say which by its id: {}",
                    more.len(),
                    more.join(", ")
                ),
            }
        })?;
        ensure!(machine["phase"] == "running", "the machine does not run");
        Self::read(&machine)
    }

    /// Starts a copy beside the machine, from a point that is ready, on copies
    /// of its disks. It may send nothing to the outside.
    pub fn copy(&self, point: &str, name: &str, network: &str) -> Result<Self> {
        let disks = &json(&["point", "get", point])?["disks"];
        let mut boot = None;
        let mut words = vec![];
        for disk in disks.as_array().context("the point has no disks")? {
            let (at, frozen) = (text(disk, "name")?, text(disk, "disk")?);
            let copy = make(&["disk", "copy", &frozen, "--name", name])?;
            run(&["disk", "wait", &copy])?;
            if at == "boot" {
                boot = Some(copy);
            } else {
                words.extend(["--block".to_owned(), format!("{at}={copy}")]);
            }
        }
        let boot = boot.context("the point has no boot disk")?;
        let net = format!("{}={network}", self.net);
        let sends = format!("{}=none", self.net);
        let mut all = vec!["machine", "create", &boot, "--point", point];
        all.extend(["--name", name, "--on", &self.worker]);
        all.extend(["--net", &net, "--egress", &sends]);
        all.extend(words.iter().map(String::as_str));
        let id = make(&all)?;
        Self::read(&json(&["machine", "get", &id])?)
    }
}

/// The ids of what is called `name` among the machines, disks, points or
/// networks.
pub fn called(kind: &str, name: &str) -> Result<Vec<String>> {
    let all = json(&[kind, "list"])?;
    Ok(all[format!("{kind}s")]
        .as_array()
        .with_context(|| format!("vx {kind} list has another shape"))?
        .iter()
        .filter(|one| one["name"] == name)
        .filter_map(|one| Some(one["id"].as_str()?.to_owned()))
        .collect())
}

/// The machine that runs at this address of a network, if there is one.
pub fn at(network: &str, address: Ipv4Addr) -> Result<Option<Machine>> {
    let all = json(&["machine", "list"])?;
    let all = all["machines"].as_array();
    let all = all.context("vx machine list has another shape")?;
    let running = all.iter().filter(|one| one["phase"] == "running");
    let mut running = running.filter_map(|one| Machine::running(one["id"].as_str()?).ok());
    Ok(running.find(|one| one.network == network && one.address == address))
}

/// Whether there is a worker of that name to go to.
pub fn is_worker(name: &str) -> Result<()> {
    let node = json(&["node", "get", name]);
    let node = node.with_context(|| format!("there is no worker {name}"))?;
    ensure!(node["kind"] == "worker", "{name} is not a worker");
    Ok(())
}

/// Moves a machine to another worker, live, unless it is there.
pub fn go(machine: &str, worker: &str) -> Result<()> {
    if json(&["machine", "get", machine])?["on"] != worker {
        run(&["machine", "move", machine, "--to", worker, "--wait"])?;
    }
    Ok(())
}

/// Whether a machine runs. In one that does not, or is gone, nobody can do
/// anything.
pub fn runs(machine: &str) -> Result<bool> {
    let all = json(&["machine", "list"])?;
    let all = all["machines"].as_array();
    let all = all.context("vx machine list has another shape")?;
    Ok(all
        .iter()
        .any(|one| one["id"] == machine && one["phase"] == "running"))
}

/// Tries until it works or the time is up.
pub fn until<T>(
    patience: Duration,
    pause: Duration,
    mut attempt: impl FnMut() -> Result<T>,
) -> Result<T> {
    let start = Instant::now();
    loop {
        match attempt() {
            Ok(done) => return Ok(done),
            Err(error) if start.elapsed() > patience => return Err(error),
            Err(_) => thread::sleep(pause),
        }
    }
}
