//! Programs in the kernel of this node, and their lists. All of them are pinned,
//! so they stay as they are when this program ends or is killed.

use std::fs::{self, File};
use std::io;
use std::os::fd::{AsFd, AsRawFd};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use aya::maps::{HashMap, Map, MapData};
use aya::programs::links::{FdLink, LinkOrder};
use aya::programs::tc::{TcAttach, TcAttachType};
use aya::programs::{ProgramError, SchedClassifier};
use aya::{Ebpf, EbpfLoader, Pod};

pub const PINS: &str = "/sys/fs/bpf/cleave";

pub fn device(tap: &str) -> PathBuf {
    Path::new("/sys/class/net").join(tap)
}

pub fn number(tap: &str, file: &str) -> Result<u64> {
    let path = device(tap).join(file);
    let text = fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    Ok(text.trim().parse()?)
}

pub fn index(tap: &str) -> Result<u32> {
    Ok(u32::try_from(number(tap, "ifindex")?)?)
}

/// Whoever has this is the only one to pin something, or to say to whom a
/// connection belongs: there may be more commands at a time.
pub fn turn() -> Result<File> {
    fs::create_dir_all(PINS).with_context(|| format!("making {PINS}"))?;
    let turn = File::open(PINS)?;
    turn.lock()?;
    Ok(turn)
}

/// Loads programs with the lists that are already pinned, or pins new ones.
pub fn load(_turn: &File, object: &[u8], maps: &[&str]) -> Result<Ebpf> {
    let mut loader = EbpfLoader::new();
    for map in maps {
        loader.map_pin_path(map, pin(map));
    }
    loader.load(object).with_context(|| {
        format!("loading the programs (where another version was before: remove {PINS} once nothing is open)")
    })
}

/// Takes away what another version has left, with everything that is still by its
/// lists. Nobody may need them.
pub fn clear(_turn: &File) -> Result<()> {
    for entry in fs::read_dir(PINS)? {
        fs::remove_file(entry?.path())?;
    }
    Ok(())
}

/// Where something is pinned.
pub fn pin(name: &str) -> PathBuf {
    Path::new(PINS).join(name)
}

/// A program that the kernel has taken.
pub fn taken<'a>(ebpf: &'a mut Ebpf, program: &str) -> Result<&'a mut SchedClassifier> {
    let classifier: &mut SchedClassifier = ebpf
        .program_mut(program)
        .with_context(|| format!("no program {program}"))?
        .try_into()?;
    match classifier.load() {
        Ok(()) | Err(ProgramError::AlreadyLoaded) => Ok(classifier),
        Err(error) => Err(error).with_context(|| format!("the kernel refuses {program}")),
    }
}

/// Puts a program on a device, ahead of all others, for as long as its pin is
/// there.
pub fn attach(ebpf: &mut Ebpf, program: &str, tap: &str, kind: TcAttachType) -> Result<()> {
    let classifier = taken(ebpf, program)?;
    let id = classifier
        .attach(
            index(tap)?,
            TcAttach::Tcx {
                attach_type: kind,
                order: LinkOrder::first(),
            },
        )
        .with_context(|| format!("attaching {program} to {tap}"))?;
    let link = FdLink::try_from(classifier.take_link(id)?)?;
    let pin = pin(&format!("{tap}-{program}"));
    match fs::remove_file(&pin) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    link.pin(&pin)
        .with_context(|| format!("pinning {}", pin.display()))?;
    Ok(())
}

pub fn table<K: Pod, V: Pod>(name: &str) -> Result<HashMap<MapData, K, V>> {
    let pin = pin(name);
    let data = MapData::from_pin(&pin).with_context(|| format!("opening {}", pin.display()))?;
    Ok(HashMap::try_from(Map::HashMap(data))?)
}

/// The first word of what a list says of something, if it says anything, and how
/// long all of it is. The list may be another version's.
pub fn first_word(name: &str, of: u32) -> Result<Option<(u32, usize)>> {
    /// How the kernel wants to be asked: a part of its `union bpf_attr`.
    #[repr(C)]
    struct Asks {
        list: u32,
        nothing: u32,
        of: u64,
        into: u64,
        flags: u64,
    }
    const LOOKUP: libc::c_int = 1;
    let pin = pin(name);
    if !pin.exists() {
        return Ok(None);
    }
    let list = MapData::from_pin(&pin).with_context(|| format!("opening {}", pin.display()))?;
    let long = usize::try_from(list.info()?.value_size())?;
    let mut says = vec![0_u64; long.div_ceil(size_of::<u64>()).max(1)];
    let asks = Asks {
        list: u32::try_from(list.fd().as_fd().as_raw_fd())?,
        nothing: 0,
        of: (&raw const of).expose_provenance() as u64,
        into: says.as_mut_ptr().expose_provenance() as u64,
        flags: 0,
    };
    // SAFETY: the kernel reads a number there, and writes as much as it has said.
    let done = unsafe {
        let size = size_of::<Asks>();
        libc::syscall(libc::SYS_bpf, LOOKUP, &raw const asks, size)
    };
    if done == 0 {
        let first = says[0].to_ne_bytes();
        let first = u32::from_ne_bytes([first[0], first[1], first[2], first[3]]);
        return Ok(Some((first, long)));
    }
    let error = io::Error::last_os_error();
    match error.kind() {
        io::ErrorKind::NotFound => Ok(None),
        _ => Err(error).with_context(|| format!("asking {}", pin.display())),
    }
}

/// Unpins the programs of taps that are gone.
pub fn sweep() {
    for entry in fs::read_dir(PINS).into_iter().flatten().flatten() {
        let name = entry.file_name();
        if let Some((tap, _)) = name.to_string_lossy().rsplit_once('-')
            && !device(tap).exists()
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// The clock of the programs, in nanoseconds.
pub fn now() -> u64 {
    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: there is room for the time.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &raw mut now) };
    u64::try_from(now.tv_sec * 1_000_000_000 + now.tv_nsec).unwrap_or_default()
}
