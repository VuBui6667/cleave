//! Virtax, by its own command line.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, Write};
use std::net::{Ipv4Addr, SocketAddrV4};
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

/// Runs something to its end, or until there is no time left.
pub fn output(command: &mut Command) -> Result<Output> {
    output_from(command, || ())
}

/// The same, and says so as soon as the first line of what it says is there.
pub fn output_from(command: &mut Command, begins: impl FnOnce()) -> Result<Output> {
    let command = command.stdout(Stdio::piped()).stderr(Stdio::piped());
    // SAFETY: prctl is async-signal-safe. What a killed command had begun must
    // not go on beside the one who cleans up after it.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            Ok(())
        });
    }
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
        let mut out = BufReader::new(out.expect("piped"));
        if out.read_until(b'\n', &mut stdout)? > 0 {
            begins();
        }
        out.read_to_end(&mut stdout)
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

/// Puts this very program into a machine, where it is still whole if the machine's worker
/// loses its power.
pub fn bring(machine: &str, place: &str) -> Result<()> {
    let script = "mkdir -p \"$0\" && cat >\"$0/cleave\" && chmod 700 \"$0/cleave\" && \
                  { sync \"$0/cleave\" 2>/dev/null || :; }";
    let program = File::open("/proc/self/exe")?;
    feed(machine, program, &[script, place]).context("bringing cleave into the machine")
}

/// A file without a name that has this in it.
pub fn file(text: &str) -> Result<File> {
    // SAFETY: a name that ends; what comes back is a descriptor of ours, or none.
    let mut file = match unsafe { libc::memfd_create(c"cleave".as_ptr(), libc::MFD_CLOEXEC) } {
        -1 => return Err(std::io::Error::last_os_error().into()),
        // SAFETY: it is open, and nobody else's.
        file => unsafe { File::from_raw_fd(file) },
    };
    file.write_all(text.as_bytes())?;
    file.rewind()?;
    Ok(file)
}

/// Writes a file inside a machine.
pub fn write(machine: &str, path: &str, text: &str) -> Result<()> {
    feed(machine, file(text)?, &["cat >\"$0\"", path]).with_context(|| format!("writing {path}"))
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

/// Runs a shell script inside a machine, if it does not take long.
pub fn soon(machine: &str, script: &str) -> Result<String> {
    let mut words = vec!["machine", "exec", "--no-terminal", "--timeout", "10s"];
    words.extend([machine, "--", "sh", "-c", script]);
    run(&words)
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

/// The machine of that name or id, as `vx` shows it.
fn get(which: &str) -> Result<Value> {
    json(&["machine", "get", which]).or_else(|error| match called("machine", which)?.as_slice() {
        [one] => json(&["machine", "get", one]),
        [] => Err(error),
        more => bail!(
            "{} machines are called {which}; say which by its id: {}",
            more.len(),
            more.join(", ")
        ),
    })
}

/// The id of a machine, whether it runs or not.
pub fn id(which: &str) -> Result<String> {
    text(&get(which)?, "id")
}

/// A machine, and its one net.
pub struct Machine {
    pub id: String,
    pub worker: String,
    pub net: String,
    pub network: String,
    pub address: Ipv4Addr,
    /// How much of it, in bytes.
    pub memory: u64,
    /// What it may send to the outside, as `vx` says it.
    egress: Value,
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
            worker: value["on"].as_str().unwrap_or_default().to_owned(),
            net: text(net, "name")?,
            network: text(net, "network")?,
            address: text(net, "address")?.parse()?,
            memory: value["shape"]["memory"].as_u64().unwrap_or_default(),
            egress: net["egress"].clone(),
        })
    }

    /// Whether it says nothing to anybody, its own network among them.
    pub fn is_silent(&self) -> bool {
        self.egress["silent"] == true
    }

    /// Nothing to the outside, in the words for `let_out`.
    pub fn none(&self) -> Vec<String> {
        vec![self.net.clone(), "--none".to_owned()]
    }

    /// What the machine may send to the outside, in the words for `let_out`.
    pub fn sends(&self) -> Result<Vec<String>> {
        let mut words = vec![self.net.clone()];
        match &self.egress {
            Value::Bool(true) => words.push("--all".to_owned()),
            Value::Bool(false) => words.push("--none".to_owned()),
            _ if self.is_silent() => words.push("--silent".to_owned()),
            // What no rule matches is let out.
            Value::Array(rules) if rules.is_empty() => words.push("--all".to_owned()),
            Value::Array(rules) => {
                for rule in rules {
                    words.extend(["--rule".to_owned(), self::rule(rule)?]);
                }
            }
            other => bail!("vx says that the machine may send {other} to the outside"),
        }
        Ok(words)
    }

    /// The running machine of that name or id.
    pub fn running(which: &str) -> Result<Self> {
        let machine = get(which)?;
        ensure!(machine["phase"] == "running", "the machine does not run");
        Self::read(&machine)
    }

    /// Starts a copy of the machine on this worker, from a point that is ready, on copies
    /// of its disks. It may send nothing to the outside, and if it is to be
    /// silent nothing to anybody.
    pub fn copy(&self, worker: &str, point: &str, name: &str, silent: bool) -> Result<Self> {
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
        let net = format!("{}={}", self.net, self.network);
        let that = |sends: &str| {
            let sends = format!("{}={sends}", self.net);
            let mut all = vec!["machine", "create", &boot, "--point", point];
            all.extend(["--name", name, "--on", worker]);
            all.extend(["--net", &net, "--egress", &sends]);
            all.extend(words.iter().map(String::as_str));
            make(&all)
        };
        // Not every node may know it yet, though this `vx` does.
        let id = match silent.then(|| that("silent")) {
            Some(Ok(id)) => id,
            _ => that("none")?,
        };
        Self::read(&json(&["machine", "get", &id])?)
    }
}

/// A rule for what may be sent, from how `vx` shows it to how it is told.
fn rule(rule: &Value) -> Result<String> {
    let mut words = vec![text(rule, "action")?, text(rule, "to")?];
    words.extend(rule["protocol"].as_str().map(str::to_owned));
    let ports = rule["ports"].as_array().map(Vec::as_slice);
    let ports: Vec<String> = ports
        .unwrap_or_default()
        .iter()
        .map(|port| match (port.as_u64(), &port["from"], &port["to"]) {
            (Some(one), ..) => one.to_string(),
            (None, from, to) => format!("{from}-{to}"),
        })
        .collect();
    if !ports.is_empty() {
        words.push(ports.join(","));
    }
    Ok(words.join(" "))
}

/// The disks of a machine.
pub fn disks(machine: &str) -> Result<HashSet<String>> {
    let machine = json(&["machine", "get", machine])?;
    let all = machine["shape"]["devices"].as_array();
    let all = all.context("no devices")?.iter();
    Ok(all
        .filter_map(|one| Some(one["disk"].as_str()?.to_owned()))
        .collect())
}

/// Has all of a point brought to a worker, so that a machine starts there from it, and from a
/// later one, as soon as where it was made. Virtax before 0.1.28 cannot.
pub fn keep_on(point: &str, worker: &str, patience: Duration) -> Result<()> {
    run(&["point", "pin", point, "--on", worker])?;
    until(patience, Duration::from_millis(50), || {
        let point = json(&["point", "get", point])?;
        let on = point["pinned"]["on"].as_array();
        let is_there = on.is_some_and(|all| all.iter().any(|one| one == worker));
        ensure!(is_there, "{}", point["pinned"]["waiting"]);
        Ok(())
    })
}

/// None of the points with this name is kept anywhere any more: there it takes room, and one that is
/// kept cannot be removed.
pub fn keep_nowhere(name: &str) -> Result<()> {
    for point in called("point", name)? {
        let _ = run(&["point", "unpin", &point]); // it may be kept nowhere
    }
    Ok(())
}

/// Ends a machine that nobody needs any more, and removes it with its disks.
pub fn away_with(machine: &str, patience: Duration) -> Result<()> {
    run(&["machine", "stop", machine, "--force"])?;
    until(patience, Duration::from_millis(50), || {
        run(&["machine", "remove", machine, "--disks", "all"])
    })?;
    Ok(())
}

/// Whether this `vx` knows a machine that says nothing to anybody. That of
/// Virtax 0.1.21 does not; patches/ has what teaches it.
pub fn knows_silent() -> bool {
    let help = bytes(&["machine", "egress", "--help"]);
    help.is_ok_and(|help| String::from_utf8_lossy(&help).contains("--silent"))
}

/// From now on a machine may send that to the outside.
pub fn let_out(machine: &str, sends: &[String]) -> Result<()> {
    let sends = sends.iter().map(String::as_str);
    let words: Vec<&str> = ["machine", "egress", machine]
        .into_iter()
        .chain(sends)
        .collect();
    run(&words).map(drop)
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

/// One of all machines, by one of its nets.
pub struct One {
    pub name: String,
    pub id: String,
    pub net: String,
    pub address: Ipv4Addr,
    pub worker: String,
}

/// All machines, once for each net that has an address.
pub fn machines() -> Result<Vec<One>> {
    let list = json(&["machine", "list"])?;
    let list = list["machines"].as_array();
    let mut all = vec![];
    for one in list.context("vx machine list has another shape")? {
        for net in one["shape"]["devices"].as_array().into_iter().flatten() {
            if let Some(address) = net["address"].as_str() {
                all.push(One {
                    name: one["name"].as_str().unwrap_or_default().to_owned(),
                    id: text(one, "id")?,
                    net: text(net, "name")?,
                    address: address.parse()?,
                    worker: one["on"].as_str().unwrap_or_default().to_owned(),
                });
            }
        }
    }
    Ok(all)
}

/// The addresses of all machines.
pub fn addresses() -> Result<HashSet<Ipv4Addr>> {
    Ok(machines()?.into_iter().map(|one| one.address).collect())
}

/// One of the cluster's nodes.
pub struct Node {
    pub name: String,
    pub address: Ipv4Addr,
    /// Somebody may come from outside by it.
    pub is_ingress: bool,
}

pub fn nodes() -> Result<Vec<Node>> {
    let all = json(&["node", "list"])?;
    let all = all["members"].as_array();
    let all = all.context("vx node list has another shape")?;
    let all = all.iter().map(|one| {
        Ok(Node {
            name: text(one, "name")?,
            address: text(one, "at")?.parse()?,
            is_ingress: one["kind"] == "ingress",
        })
    });
    all.collect()
}

/// A public port that leads to a machine.
pub struct Port {
    id: String,
    pub at: SocketAddrV4,
    name: String,
    range: String,
    from: Vec<String>,
    machine: String,
    net: String,
    pub port: u16,
    /// The one beside which it was made.
    beside: String,
}

/// The label that says so.
const BESIDE: &str = "cleave-beside";

impl Port {
    fn read(value: &Value) -> Result<Self> {
        let (to, from) = (&value["to"], value["from"].as_array());
        let from = from.map(Vec::as_slice).unwrap_or_default();
        let from = from.iter().filter_map(Value::as_str);
        let or_none = |text: &Value| text.as_str().unwrap_or_default().to_owned();
        Ok(Self {
            id: text(value, "id")?,
            at: SocketAddrV4::new(text(value, "address")?.parse()?, number(value, "port")?),
            name: or_none(&value["name"]),
            range: text(value, "range")?,
            from: from.map(str::to_owned).collect(),
            machine: text(to, "machine")?,
            net: text(to, "net")?,
            port: number(to, "port")?,
            beside: or_none(&value["labels"][BESIDE]),
        })
    }

    fn all() -> Result<Vec<Self>> {
        let all = json(&["port", "list"])?;
        let all = all["ports"].as_array();
        let all = all.context("vx port list has another shape")?.iter();
        let all = all.filter(|one| one["protocol"] == "tcp" && !one["to"].is_null());
        all.map(Self::read).collect()
    }

    /// Those by which somebody comes to these ports of a machine.
    pub fn of(machine: &str, ports: &[u16]) -> Result<Vec<Self>> {
        let mut all = Self::all()?;
        all.retain(|one| one.machine == machine && ports.contains(&one.port));
        Ok(all)
    }

    /// Another one of this name beside it, unless it is there: for whoever may
    /// come by this one, and to the same port of a copy.
    pub fn beside(&self, name: &str, copy: &str) -> Result<SocketAddrV4> {
        let mut all = Self::all()?.into_iter();
        if let Some(one) = all.find(|one| one.name == name && one.beside == self.id) {
            return Ok(one.at);
        }
        let (to, address) = (
            format!("{copy}:{}:{}", self.net, self.port),
            self.at.ip().to_string(),
        );
        let beside = format!("{BESIDE}={}", self.id);
        let mut words = vec!["port", "allocate", &self.range, "tcp", "--name", name];
        words.extend(["--address", &address, "--to", &to, "--label", &beside]);
        words.extend(self.from.iter().flat_map(|from| ["--from", from]));
        Ok(Self::read(&json(&words)?)?.at)
    }
}

fn number(value: &Value, field: &str) -> Result<u16> {
    let number = value[field].as_u64().and_then(|one| one.try_into().ok());
    number.with_context(|| format!("vx says nothing of {field}"))
}

/// Whether there is a worker of that name to go to.
pub fn is_worker(name: &str) -> Result<()> {
    let node = json(&["node", "get", name]);
    let node = node.with_context(|| format!("there is no worker {name}"))?;
    ensure!(node["kind"] == "worker", "{name} is not a worker");
    Ok(())
}

/// Whether a machine is on this worker.
pub fn is_on(machine: &str, worker: &str) -> Result<bool> {
    Ok(json(&["machine", "get", machine])?["on"] == worker)
}

/// Moves a machine to another worker, live, unless it is there.
pub fn go(machine: &str, worker: &str) -> Result<()> {
    if !is_on(machine, worker)? {
        run(&["machine", "move", machine, "--to", worker, "--wait"])?;
    }
    Ok(())
}

/// Whether a machine is running, stopped, paused or hibernated, if there is one.
pub fn phase(machine: &str) -> Result<Option<String>> {
    let all = json(&["machine", "list"])?;
    let all = all["machines"].as_array();
    let all = all.context("vx machine list has another shape")?;
    let one = all.iter().find(|one| one["id"] == machine);
    one.map(|one| text(one, "phase")).transpose()
}

/// Whether a machine runs. In one that does not, or is gone, nobody can do
/// anything.
pub fn runs(machine: &str) -> Result<bool> {
    Ok(phase(machine)?.is_some_and(|phase| phase == "running"))
}

/// Stops a machine, unless it is.
pub fn halt(machine: &str) -> Result<()> {
    comes_to_be(machine, "stopped", "stop")
}

/// Starts a machine that is stopped, unless it runs.
pub fn boot(machine: &str) -> Result<()> {
    comes_to_be(machine, "running", "start")
}

fn comes_to_be(machine: &str, wanted: &str, how: &str) -> Result<()> {
    let is = || phase(machine)?.with_context(|| format!("there is no machine {machine}"));
    if is()? != wanted {
        run(&["machine", how, machine])?;
    }
    until(Duration::from_secs(60), Duration::from_millis(200), || {
        let is = is()?;
        ensure!(is == wanted, "the machine is {is}");
        Ok(())
    })
}

/// Whether a machine says that what `bring` has put there is not there: it may
/// have started again since, from another disk.
pub fn lacks(machine: &str, place: &str) -> Result<bool> {
    let script = format!("if [ -s '{place}/cleave' ]; then echo there; else echo gone; fi");
    Ok(inside(machine, &script)? == "gone")
}

/// Whether somebody in a machine waits at all of these ports for those who come.
/// That it runs does not say so: it may have started just now.
pub fn serves(machine: &str, ports: &[u16]) -> Result<bool> {
    // The kernel shows those that wait before all others.
    let script = "for all in /proc/net/tcp /proc/net/tcp6; do [ ! -e $all ] || { read -r _; while \
                  read -r _ at _ is _ && [ $is = 0A ]; do echo $at; done; } <$all; done; echo end";
    let mut words = vec!["machine", "exec", "--no-terminal", "--timeout", "5s"];
    words.extend([machine, "--", "sh", "-c", script]);
    let shown = run(&words)?;
    // That nobody waits there is believed only if nothing of the answer is missing.
    let shown = shown.strip_suffix("end");
    Ok(are_open(shown.context("it has not said all of it")?, ports))
}

/// Whether all of these ports are among those that the kernel shows as open, by
/// more than the loopback.
fn are_open(shown: &str, ports: &[u16]) -> bool {
    let open = shown.lines().filter_map(|at| {
        let (address, port) = at.split_once(':')?;
        let is_inner = match address.len() {
            8 => address.ends_with("7F"),
            _ => address == "00000000000000000000000001000000",
        };
        let port = u16::from_str_radix(port, 16).ok();
        port.filter(|_| !is_inner)
    });
    let open: HashSet<u16> = open.collect();
    ports.iter().all(|port| open.contains(port))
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_port_is_open_if_it_can_be_reached() {
        let shown = "00000000:1F90\n0100007F:0050\n00000000000000000000000000000000:01BB\n\
                     00000000000000000000000001000000:0016";
        assert!(are_open(shown, &[8080]));
        assert!(are_open(shown, &[443, 8080]));
        assert!(!are_open(shown, &[8080, 80]), "80 is open within only");
        assert!(!are_open(shown, &[22]), "and so is 22");
        assert!(!are_open("", &[8080]));
    }

    #[test]
    fn what_a_machine_may_send_is_told_as_it_was_said() {
        let of = |egress: Value| {
            let machine = Machine {
                id: "mch_1".to_owned(),
                worker: String::new(),
                net: "eth0".to_owned(),
                network: String::new(),
                address: Ipv4Addr::LOCALHOST,
                memory: 0,
                egress,
            };
            machine.sends().map(|words| words.join(" "))
        };
        assert_eq!(of(json!(true)).unwrap(), "eth0 --all");
        assert_eq!(of(json!(false)).unwrap(), "eth0 --none");
        assert_eq!(of(json!({"silent": true})).unwrap(), "eth0 --silent");
        assert_eq!(of(json!([])).unwrap(), "eth0 --all");
        let rules = json!([
            {"action": "allow", "to": "10.0.0.0/8", "ports": []},
            {"action": "deny", "to": "0.0.0.0/0", "protocol": "tcp", "ports": [25, {"from": 8000, "to": 8099}]},
        ]);
        assert_eq!(
            of(rules).unwrap(),
            "eth0 --rule allow 10.0.0.0/8 --rule deny 0.0.0.0/0 tcp 25,8000-8099"
        );
        assert!(of(Value::Null).is_err(), "it is not guessed");
    }
}
