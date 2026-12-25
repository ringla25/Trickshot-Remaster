//! The tools of the remake, fetched by the installer from their makers: Upscayl's upscaler (AGPL-3.0) and two of the
//! models it comes with. They are not part of this project and leave the computer when the pictures are done.
//! Every file must match the sum written here, or it is not used.
use crate::{disc::Disc, remaster};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

type Res<T> = Result<T, String>;

struct Fetch {
    name: &'static str,
    url: &'static str,
    size: u64,
    sum: &'static str,
}
#[cfg(not(windows))]
const PROGRAM: Fetch = Fetch {
    name: "upscaler.zip",
    url: "https://github.com/upscayl/upscayl-ncnn/releases/download/20251207-174704/upscayl-bin-20251207-174704-linux.zip",
    size: 3_952_825,
    sum: "a9fab3c770b62f2b7a35d8d6d61eb4e8b3aef79128b665c919d080b85a2292f2",
};
#[cfg(windows)]
const PROGRAM: Fetch = Fetch {
    name: "upscaler.zip",
    url: "https://github.com/upscayl/upscayl-ncnn/releases/download/20251207-174704/upscayl-bin-20251207-174704-windows.zip",
    size: 2_421_760,
    sum: "1f0f65c5d2ade866555e2ac467d35952c35a47080a4060fe56a1ab028f67258a",
};
macro_rules! model {
    ($n:literal) => {
        concat!("https://raw.githubusercontent.com/upscayl/upscayl/a00d55fee90e0f9435d5eaa86e76700df8199af8/resources/models/", $n)
    };
}
const MODELS: [Fetch; 4] = [
    Fetch { name: "upscayl-standard-4x.param", url: model!("upscayl-standard-4x.param"), size: 116_029, sum: "35330ececcea33b6c397a72548e788d5d53becee4734c50b7fada36e89f10a86" },
    Fetch { name: "upscayl-standard-4x.bin", url: model!("upscayl-standard-4x.bin"), size: 33_424_520, sum: "713ee713b0353afaa27976f0563a64a5043bd70b9bd8936c2e26e25ebcdbcddf" },
    Fetch { name: "digital-art-4x.param", url: model!("digital-art-4x.param"), size: 30_290, sum: "2b8fb6e0ae4d2d85704ca08c119a2f5ea40add4f2ecd512eb7f4cd44b6127ed4" },
    Fetch { name: "digital-art-4x.bin", url: model!("digital-art-4x.bin"), size: 8_943_500, sum: "fe01c269cfd10cdef8e018ab66ebe750cf79c7af4d1f9c16c737e1295229bacc" },
];

fn matches(f: &Fetch, data: &[u8]) -> bool {
    let sum: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
    data.len() as u64 == f.size && sum == f.sum
}

/// Child processes without a console window.
fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// Hears how much is done and what comes next; answers false to stop.
pub type Tell<'a> = &'a (dyn Fn(f32, &str) -> bool + Sync);
pub const STOPPED: &str = "Setup was stopped.";
const NO_NET: &str = "The download did not succeed. Check the internet connection and try again.";

/// Waits for a program, asking `go` all the while whether to go on.
fn wait(mut c: std::process::Child, go: impl Fn() -> bool) -> Res<bool> {
    loop {
        if let Some(s) = c.try_wait().map_err(|e| e.to_string())? {
            return Ok(s.success());
        }
        if !go() {
            let _ = c.kill();
            let _ = c.wait();
            return Err(STOPPED.into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(not(windows))]
fn download(url: &str, to: &Path, go: impl Fn() -> bool) -> Res<()> {
    let mut curl = quiet("curl");
    curl.args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--retry", "3", "--connect-timeout", "20", "--speed-limit", "1000", "--speed-time", "60", "-o"]).arg(to).arg(url);
    let mut wget = quiet("wget");
    wget.args(["-q", "--https-only", "--tries=3", "--timeout=60", "-O"]).arg(to).arg(url);
    let c = curl.spawn().or_else(|_| wget.spawn()).map_err(|_| "Neither curl nor wget is on this computer; one of them is needed for the download.")?;
    if wait(c, go)? { Ok(()) } else { Err(NO_NET.into()) }
}
#[cfg(windows)]
fn download(url: &str, to: &Path, go: impl Fn() -> bool) -> Res<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "urlmon")]
    extern "system" {
        fn URLDownloadToFileW(caller: *const u8, url: *const u16, file: *const u16, reserved: u32, tell: *const u8) -> i32;
    }
    let u: Vec<u16> = url.encode_utf16().chain([0]).collect();
    let f: Vec<u16> = to.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: both strings end with a zero and outlive the call; the other arguments may be empty.
    let r = unsafe { URLDownloadToFileW(std::ptr::null(), u.as_ptr(), f.as_ptr(), 0, std::ptr::null()) };
    if !go() {
        return Err(STOPPED.into());
    }
    if r == 0 { Ok(()) } else { Err(NO_NET.into()) }
}

/// Takes the one program out of the upscaler's zip.
fn program(zip: &[u8]) -> Option<Vec<u8>> {
    let n = |at: usize, k: usize| zip.get(at..at + k).map(|b| b.iter().rev().fold(0usize, |a, b| a << 8 | *b as usize));
    let end = (0..zip.len().checked_sub(21)?).rev().find(|i| zip[*i..].starts_with(b"PK\x05\x06"))?;
    let (count, mut at) = (n(end + 10, 2)?, n(end + 16, 4)?);
    for _ in 0..count {
        let (kind, packed, size, from) = (n(at + 10, 2)?, n(at + 20, 4)?, n(at + 24, 4)?, n(at + 42, 4)?);
        let name = zip.get(at + 46..at + 46 + n(at + 28, 2)?)?;
        if name.ends_with(b"/upscayl-bin") || name.ends_with(b"/upscayl-bin.exe") {
            let z = from + 30 + n(from + 26, 2)? + n(from + 28, 2)?;
            let z = zip.get(z..z + packed)?;
            let out = if kind == 0 { z.to_vec() } else { miniz_oxide::inflate::decompress_to_vec_with_limit(z, size).ok()? };
            return (out.len() == size).then_some(out);
        }
        at += 46 + n(at + 28, 2)? + n(at + 30, 2)? + n(at + 32, 2)?;
    }
    None
}

fn count(dir: &Path) -> usize {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "png")).count()
}

/// Makes the remake's data in `out`, with everything in between in `work`.
pub fn remake(d: &Disc, work: &Path, out: &Path, tell: Tell) -> Res<()> {
    let io = |e: std::io::Error| e.to_string();
    // The upscaler insists on this name.
    let tools = work.join("models");
    std::fs::create_dir_all(&tools).map_err(io)?;
    let total: u64 = MODELS.iter().chain([&PROGRAM]).map(|f| f.size).sum();
    let mut had = 0;
    let mut upscaler = PathBuf::new();
    for f in MODELS.iter().chain([&PROGRAM]) {
        let to = tools.join(f.name);
        let what = format!("Downloading {} ({:.1} MB)", f.name, f.size as f32 / 1e6);
        download(f.url, &to, || {
            let have = had + std::fs::metadata(&to).map_or(0, |m| m.len());
            tell(0.2 * have as f32 / total as f32, &what)
        })?;
        let data = std::fs::read(&to).map_err(io)?;
        if !matches(f, &data) {
            return Err(format!("{} is not the file that was expected, so it was not used.", f.name));
        }
        if f.name == PROGRAM.name {
            upscaler = tools.join(if cfg!(windows) { "upscaler.exe" } else { "upscaler" });
            std::fs::write(&upscaler, program(&data).ok_or("The upscaler's archive cannot be read.")?).map_err(io)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&upscaler, std::fs::Permissions::from_mode(0o755)).map_err(io)?;
            }
        }
        had += f.size;
    }
    tell(0.2, "Reading the disc");
    remaster::before(d, work)?;
    let sets = [remaster::STD, remaster::ART].map(|m| (m, count(&work.join(m))));
    let all = sets[0].1 + sets[1].1;
    let mut done = 0;
    for (m, n) in sets {
        let to = work.join(format!("{m}.out"));
        let c = quiet(&upscaler).arg("-i").arg(work.join(m)).arg("-o").arg(&to).arg("-m").arg(&tools).args(["-n", m, "-s", "4", "-f", "png"]).current_dir(&tools).spawn().map_err(|e| format!("The upscaler did not start: {e}"))?;
        let good = wait(c, || {
            let have = done + count(&to);
            tell(0.2 + 0.7 * have as f32 / all as f32, &format!("Enlarging picture {} of {all}", (have + 1).min(all)))
        })?;
        if !good || count(&to) != n {
            return Err(if cfg!(windows) {
                "The upscaler could not finish. It needs a graphics card with Vulkan and its newest driver. The Minimal version does not need it."
            } else {
                "The upscaler could not finish. It needs a graphics card with Vulkan, its driver, and the libraries libvulkan and libgomp. The Minimal version does not need them."
            }
            .into());
        }
        done += n;
    }
    remaster::after(d, work, out, &|k| {
        tell(0.9 + 0.1 * k, "Finishing the pictures");
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_file_is_refused() {
        let f = Fetch { name: "x", url: "", size: 3, sum: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" };
        assert!(matches(&f, b"abc"));
        assert!(!matches(&f, b"abd") && !matches(&f, b"abcd"));
        assert!(program(b"not a zip at all, only some text").is_none());
    }
}
