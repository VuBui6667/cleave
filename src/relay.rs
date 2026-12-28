//! What leads new connections from one machine to the other once the two have
//! parted, and no tunnel is between them any more.
//!
//! A container that lives in the other machine is still here by its name, with
//! this very program in the place of its own: the stand-in. It listens where
//! the container listened. The other machine has a door, a small container of
//! Cleave's own, which lets in whoever knows the word that only the two
//! machines share, and leads to the container that is asked for. Docker starts
//! both, so they are there after a restart as well.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, TcpListener, TcpStream, ToSocketAddrs};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::{self, Builder};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::container::LEFT;
use crate::netlink::TUNNEL_PORT;

const PATIENCE: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(200);
const SHORT: Duration = Duration::from_millis(500);
/// Two threads for each connection need little.
const STACK: usize = 64 << 10;

/// The other machine's door, and what opens it.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Door {
    pub at: SocketAddrV4,
    pub word: String,
}

/// Where a container listens.
#[derive(Serialize, Deserialize, Default)]
pub struct Listens {
    pub ports: Vec<u16>,
    /// Its sockets in the file system, each with the port at which the same
    /// process listens: a health check often asks there.
    pub sockets: Vec<(PathBuf, u16)>,
}

/// What this program is to do in a container that says so.
#[derive(Serialize, Deserialize)]
pub enum Task {
    StandIn {
        /// Who is not here, and where they are.
        text: String,
        /// By what name the other machine's Docker knows them.
        name: String,
        listens: Listens,
        /// The way to them, and then other ways.
        doors: Vec<Door>,
    },
    Door {
        word: String,
    },
}

impl Task {
    /// One that has left before leaves by another door too, if only the rest of
    /// its machine goes on elsewhere. Gives whether that is new.
    pub fn leads_by(&mut self, door: &Door) -> bool {
        match self {
            Self::StandIn { doors, .. } if !doors.contains(door) => {
                doors.push(door.clone());
                true
            }
            _ => false,
        }
    }
}

/// Does what the container says, for as long as it runs.
pub fn run(task: &str) -> Result<()> {
    extern "C" fn end(_: i32) {
        // SAFETY: _exit is async-signal-safe.
        unsafe { libc::_exit(0) }
    }
    // The first process of a container is deaf to what it does not listen to.
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGQUIT] {
        // SAFETY: the function does nothing that a signal may not do.
        unsafe { libc::signal(signal, end as *const () as libc::sighandler_t) };
    }
    // Everybody who comes takes two descriptors, and Docker may allow a thousand.
    // SAFETY: a limit, which getrlimit fills in.
    unsafe {
        let mut limit = std::mem::zeroed::<libc::rlimit>();
        if libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit) == 0 {
            limit.rlim_cur = limit.rlim_max;
            libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit);
        }
    }
    match serde_json::from_str(task).with_context(|| format!("reading {LEFT}"))? {
        Task::StandIn {
            text,
            name,
            listens,
            doors,
        } => {
            note!("{text} New connections are led there.");
            let doors = Arc::new(doors);
            let lead = |port: u16| {
                let (doors, ask) = (doors.clone(), format!("{name} {port}"));
                move |from| lead(from, &doors, &ask)
            };
            for port in listens.ports {
                match listen(port) {
                    Ok(at) => serve(move || Ok(at.accept()?.0.into()), lead(port))?,
                    Err(error) => note!("port {port}: {error}"),
                }
            }
            for (path, port) in listens.sockets {
                let _ = fs::remove_file(&path);
                match UnixListener::bind(&path) {
                    Ok(at) => {
                        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o777));
                        serve(move || Ok(at.accept()?.0.into()), lead(port))?;
                    }
                    Err(error) => note!("{}: {error}", path.display()),
                }
            }
        }
        Task::Door { word } => {
            let at = listen(TUNNEL_PORT)?;
            let word = Arc::new(word);
            serve(
                move || Ok(at.accept()?.0.into()),
                move |from| let_in(from, &word),
            )?;
        }
    }
    loop {
        thread::park();
    }
}

fn listen(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv6Addr::UNSPECIFIED, port))
        .or_else(|_| TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)))
}

/// Takes whoever comes, each on a thread of its own.
fn serve(
    accept: impl Fn() -> io::Result<OwnedFd> + Send + 'static,
    lead: impl Fn(File) -> Result<()> + Clone + Send + 'static,
) -> Result<()> {
    /// Says it once, and not for everybody who tries again.
    fn say(error: &str) {
        static BEFORE: Mutex<String> = Mutex::new(String::new());
        let mut before = BEFORE.lock().expect("no panic");
        if *before != error {
            note!("{error}");
            error.clone_into(&mut before);
        }
    }
    let all = move || {
        loop {
            let Ok(from) = accept() else {
                thread::sleep(Duration::from_millis(100)); // too many are open
                continue;
            };
            let lead = lead.clone();
            let _ = Builder::new().stack_size(STACK).spawn(move || {
                if let Err(error) = lead(from.into()) {
                    say(&format!("{error:#}"));
                }
            });
        }
    };
    Builder::new().stack_size(STACK).spawn(all)?;
    Ok(())
}

/// The stand-in: through the other machine's door, to the one it stands for.
fn lead(from: File, doors: &[Door], ask: &str) -> Result<()> {
    let (mut there, word) = reach(doors)?;
    writeln!(there, "{word} {ask}")?;
    join(&from, &OwnedFd::from(there).into())
}

/// The first door that opens. That machine may have parted a moment later than
/// this one, or be about to start again.
fn reach(doors: &[Door]) -> Result<(TcpStream, &str)> {
    /// The one that has opened last, so that nobody waits for others again.
    static LAST: AtomicUsize = AtomicUsize::new(0);
    let begun = Instant::now();
    let mut one = LAST.load(Relaxed);
    let mut tried = 0;
    loop {
        let door = doors.get(one % doors.len().max(1)).context("no door")?;
        let waited = begun.elapsed();
        match TcpStream::connect_timeout(&door.at.into(), waited.max(SHORT)) {
            Ok(there) => {
                LAST.store(one % doors.len(), Relaxed);
                return Ok((there, &door.word));
            }
            Err(error) if waited > PATIENCE => {
                return Err(error).context(format!("the other machine's door, {}", door.at));
            }
            Err(_) => {}
        }
        (one, tried) = (one + 1, tried + 1);
        if tried % doors.len() == 0 {
            thread::sleep(PAUSE);
        }
    }
}

/// The door: whoever knows the word gets to the container that they ask for.
fn let_in(from: File, word: &str) -> Result<()> {
    let mut from = TcpStream::from(OwnedFd::from(from));
    from.set_read_timeout(Some(PATIENCE))?;
    // Not a byte more than the line: what follows is for the container.
    let (mut line, mut byte) = (vec![], [0]);
    while line.len() < 512 {
        match from.read(&mut byte) {
            Ok(1) if byte[0] != b'\n' => line.push(byte[0]),
            Ok(1) => break,
            _ => return Ok(()),
        }
    }
    from.set_read_timeout(None)?;
    let line = String::from_utf8_lossy(&line).into_owned();
    let mut words = line.split(' ');
    if words.next() != Some(word) {
        bail!("somebody came who does not know the word");
    }
    let (Some(name), Some(port)) = (words.next(), words.next()) else {
        return Ok(writeln!(from, "open")?); // they only want to know
    };
    let all = (name, port.parse::<u16>()?).to_socket_addrs();
    let all = all.with_context(|| format!("{name} does not run here"))?;
    let mut there = Err(ErrorKind::NotFound.into());
    for at in all {
        there = there.or_else(|_| TcpStream::connect_timeout(&at, PATIENCE));
    }
    let there = there.with_context(|| format!("{name}, port {port}"))?;
    join(&OwnedFd::from(from).into(), &OwnedFd::from(there).into())
}

/// Whether the other machine's door is open. It is once that one has parted,
/// and not before.
pub fn is_open(door: &Door) -> bool {
    let ask = || -> Result<String> {
        let mut there = TcpStream::connect_timeout(&door.at.into(), SHORT)?;
        there.set_read_timeout(Some(SHORT))?;
        writeln!(there, "{}", door.word)?;
        let mut answer = String::new();
        there.read_to_string(&mut answer)?;
        Ok(answer)
    };
    ask().is_ok_and(|answer| answer == "open\n")
}

/// Carries what either says to the other, until both have ended.
fn join(one: &File, other: &File) -> Result<()> {
    for end in [one, other] {
        let set = |level, option, value: i32| {
            // SAFETY: a value of the size that is said. A socket in the file
            // system has none of these options.
            unsafe {
                libc::setsockopt(end.as_raw_fd(), level, option, (&raw const value).cast(), 4)
            }
        };
        set(libc::IPPROTO_TCP, libc::TCP_NODELAY, 1);
        // A machine that is gone says nothing: after a minute it has ended.
        set(libc::SOL_SOCKET, libc::SO_KEEPALIVE, 1);
        set(libc::IPPROTO_TCP, libc::TCP_KEEPIDLE, 30);
        set(libc::IPPROTO_TCP, libc::TCP_KEEPINTVL, 10);
        set(libc::IPPROTO_TCP, libc::TCP_KEEPCNT, 3);
    }
    thread::scope(|scope| {
        let back = Builder::new().stack_size(STACK);
        back.spawn_scoped(scope, || carry(other, one))?;
        carry(one, other);
        Ok(())
    })
}

fn carry(mut from: &File, mut to: &File) {
    let end = |which: &File, how| {
        // SAFETY: shutdown has no conditions.
        unsafe { libc::shutdown(which.as_raw_fd(), how) };
    };
    let mut buffer = vec![0; 64 << 10];
    loop {
        match from.read(&mut buffer) {
            // It has said everything, and may still listen.
            Ok(0) => return end(to, libc::SHUT_WR),
            Ok(length) if to.write_all(&buffer[..length]).is_ok() => {}
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            _ => break,
        }
    }
    end(from, libc::SHUT_RDWR);
    end(to, libc::SHUT_RDWR);
}

/// This program and what it is to do, and nothing else: the files of an image,
/// as `docker import` takes them.
pub fn image(program: &[u8], task: &Task) -> Result<Vec<u8>> {
    let task = serde_json::to_vec(task)?;
    let mut all = vec![];
    for (name, mode, body) in [
        ("cleave", 0o755, program),
        (LEFT.trim_start_matches('/'), 0o600, &task),
    ] {
        let mut head = [0; 512];
        let mut put = |at: usize, text: &str| {
            head[at..at + text.len()].copy_from_slice(text.as_bytes());
        };
        put(0, name);
        put(100, &format!("{mode:07o}"));
        put(108, "0000000");
        put(116, "0000000");
        put(124, &format!("{:011o}", body.len()));
        put(136, "00000000000");
        put(148, "        "); // as the sum is made
        put(156, "0");
        put(257, "ustar\x0000");
        let sum: u32 = head.iter().map(|byte| u32::from(*byte)).sum();
        head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        all.extend(head);
        all.extend(body);
        all.resize(all.len().next_multiple_of(512), 0);
    }
    all.resize(all.len() + 1024, 0);
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Shutdown;
    use std::os::unix::net::UnixStream;

    /// How long an answer may take: a test that waits for ever says nothing.
    const LONG: Option<Duration> = Some(Duration::from_secs(20));

    fn connect(listens: &TcpListener) -> TcpStream {
        let one = TcpStream::connect(listens.local_addr().unwrap()).unwrap();
        one.set_read_timeout(LONG).unwrap();
        one.set_write_timeout(LONG).unwrap();
        one
    }

    /// A container that says everything twice, a door before it, and a stand-in
    /// in the other machine: where it listens.
    fn stand_in(word: &'static str) -> (Door, TcpListener) {
        let one = || TcpListener::bind("127.0.0.1:0").unwrap();
        let (container, door, stand_in) = (one(), one(), one());
        let port = container.local_addr().unwrap().port();
        thread::spawn(move || {
            for from in container.incoming() {
                let mut from = from.unwrap();
                let mut said = vec![];
                from.read_to_end(&mut said).unwrap();
                from.write_all(&said.repeat(2)).unwrap();
            }
        });
        let at = SocketAddrV4::new(Ipv4Addr::LOCALHOST, door.local_addr().unwrap().port());
        serve(
            move || Ok(door.accept()?.0.into()),
            |from| let_in(from, "sesame"),
        )
        .unwrap();
        let word = word.to_owned();
        let there = Door { at, word };
        let (own, ask) = (there.clone(), format!("localhost {port}"));
        let listens = stand_in.try_clone().unwrap();
        serve(
            move || Ok(stand_in.accept()?.0.into()),
            move |from| lead(from, std::slice::from_ref(&own), &ask),
        )
        .unwrap();
        (there, listens)
    }

    #[test]
    fn who_knows_the_word_is_led_to_the_container() {
        let (door, listens) = stand_in("sesame");
        assert!(is_open(&door));
        let mut one = connect(&listens);
        // More than what is read at once; it is answered when it has ended.
        let much: Vec<u8> = (0..300_000_u32).flat_map(u32::to_ne_bytes).collect();
        one.write_all(&much).unwrap();
        one.shutdown(Shutdown::Write).unwrap();
        let mut answer = vec![];
        one.read_to_end(&mut answer).unwrap();
        assert!(answer == much.repeat(2), "{} bytes", answer.len());
    }

    #[test]
    fn a_second_door_is_added_to_the_first() {
        let door = |port| Door {
            at: SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
            word: "sesame".to_owned(),
        };
        let mut task = Task::StandIn {
            text: String::new(),
            name: String::new(),
            listens: Listens::default(),
            doors: vec![door(1)],
        };
        assert!(task.leads_by(&door(2)));
        assert!(!task.leads_by(&door(2)));
        assert!(matches!(task, Task::StandIn { doors, .. } if doors == [door(1), door(2)]));
    }

    #[test]
    fn where_one_door_is_closed_another_may_be_open() {
        let (open, _) = stand_in("sesame");
        let nobody = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = SocketAddrV4::new(Ipv4Addr::LOCALHOST, nobody.local_addr().unwrap().port());
        drop(nobody);
        let word = "other".to_owned();
        let doors = [Door { at, word }, open];
        for _ in 0..3 {
            assert_eq!(reach(&doors).unwrap().1, "sesame");
        }
    }

    #[test]
    fn who_does_not_know_it_is_not() {
        let (door, listens) = stand_in("guess");
        assert!(!is_open(&door));
        let mut one = connect(&listens);
        let mut answer = vec![];
        let _ = one.read_to_end(&mut answer);
        assert!(answer.is_empty());
    }

    #[test]
    fn a_socket_in_the_file_system_is_led_as_well() {
        let (one, other) = UnixStream::pair().unwrap();
        one.set_read_timeout(LONG).unwrap();
        let (mut there, far) = UnixStream::pair().unwrap();
        thread::spawn(move || {
            let file = |end: UnixStream| File::from(OwnedFd::from(end));
            join(&file(other), &file(far)).unwrap();
        });
        there.write_all(b"ready").unwrap();
        there.shutdown(Shutdown::Write).unwrap();
        let mut answer = String::new();
        (&one).read_to_string(&mut answer).unwrap();
        assert_eq!(answer, "ready");
    }

    #[test]
    fn a_stand_in_listens_where_the_other_did_in_the_file_system() {
        let (door, container) = stand_in("sesame");
        let place = std::env::temp_dir().join(format!("cleave-{}.socket", std::process::id()));
        // The one that it leads to stands for another one here: one more on the way.
        let port = container.local_addr().unwrap().port();
        let task = Task::StandIn {
            text: String::new(),
            name: "localhost".to_owned(),
            listens: Listens {
                sockets: [(place.clone(), port)].into(),
                ..Listens::default()
            },
            doors: vec![door],
        };
        let task = serde_json::to_string(&task).unwrap();
        thread::spawn(move || run(&task).unwrap());
        let begun = Instant::now();
        let mut one = loop {
            match UnixStream::connect(&place) {
                Ok(one) => break one,
                Err(error) if begun.elapsed() > LONG.unwrap() => panic!("{error}"),
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
        };
        one.set_read_timeout(LONG).unwrap();
        one.write_all(b"ready ").unwrap();
        one.shutdown(Shutdown::Write).unwrap();
        let mut answer = String::new();
        one.read_to_string(&mut answer).unwrap();
        let _ = fs::remove_file(place);
        assert_eq!(answer, "ready ready ");
    }

    #[test]
    fn whoever_comes_after_an_error_is_led_as_well() {
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let listens = door.try_clone().unwrap();
        let tried = AtomicUsize::new(0);
        let accept = move || match tried.fetch_add(1, Relaxed) {
            0 => Err(io::Error::from_raw_os_error(libc::EMFILE)),
            _ => Ok(door.accept()?.0.into()),
        };
        serve(accept, |from| Ok((&from).write_all(b"here")?)).unwrap();
        let mut answer = String::new();
        connect(&listens).read_to_string(&mut answer).unwrap();
        assert_eq!(answer, "here");
    }

    #[test]
    fn it_is_asked_whether_a_silent_end_is_still_there() {
        let (_, listens) = stand_in("sesame");
        let _one = connect(&listens);
        let port = format!(":{:04X}", listens.local_addr().unwrap().port());
        // The kernel's list: the own end, the other, the state (1: open), what
        // is on its way, and which clock runs (2: until the next question).
        let asks = || {
            let all = fs::read_to_string("/proc/self/net/tcp").unwrap();
            all.lines().any(|line| {
                let words: Vec<_> = line.split_whitespace().collect();
                words[1].ends_with(&port) && words[3] == "01" && words[5].starts_with("02:")
            })
        };
        let begun = Instant::now();
        while !asks() {
            assert!(begun.elapsed() < LONG.unwrap(), "nobody asks");
            thread::sleep(Duration::from_millis(10));
        }
    }
}
