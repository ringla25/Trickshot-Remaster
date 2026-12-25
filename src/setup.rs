//! What the installer does: carries the program at the end of itself, makes the game's pictures, sounds and texts from
//! the original disc, puts everything in place, and takes away again exactly what it put there. The wizard around it is `src/bin/setup.rs`.
//!
//! Layout of an installer: program | each file deflated | list | where the list starts (8 bytes) | MAGIC.
use flate2::{read::DeflateDecoder, write::DeflateEncoder, Compression};
use crate::{disc::Disc, remaster, tools};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};

const MAGIC: &[u8; 8] = b"TRKSETUP";
/// Kept in the game's folder: every file put there and every shortcut made.
const LIST: &str = "installed.txt";
pub const GAME: &str = if cfg!(windows) { "trickshot.exe" } else { "trickshot" };
pub const REMOVER: &str = if cfg!(windows) { "uninstall.exe" } else { "uninstall" };
/// What the wizard itself needs to draw: its own in the installer's `looks/`, the game's when uninstalling.
pub const LOOKS: [&str; 4] = ["font.png", "font.txt", "chrome.png", "splash.png"];

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub size: u64,
    at: u64,
    packed: u64,
    sum: String,
}

pub struct Payload {
    file: PathBuf,
    /// Length of the bare program in front.
    pub stub: u64,
    pub items: Vec<Item>,
}

fn bad(s: impl Into<String>) -> io::Error {
    io::Error::other(s.into())
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Joins a program and files, given as (name in the game's folder, where it is now), into an installer.
pub fn pack(stub: &Path, files: &[(String, PathBuf)], out: &Path) -> io::Result<()> {
    let mut w = BufWriter::new(File::create(out)?);
    let mut at = io::copy(&mut File::open(stub)?, &mut w)?;
    let mut list = format!("stub {at}\n");
    for (name, from) in files {
        let data = std::fs::read(from)?;
        let mut e = DeflateEncoder::new(Vec::new(), Compression::best());
        e.write_all(&data)?;
        let z = e.finish()?;
        w.write_all(&z)?;
        list += &format!("{at} {} {} {} {name}\n", z.len(), data.len(), hex(&Sha256::digest(&data)));
        at += z.len() as u64;
    }
    w.write_all(list.as_bytes())?;
    w.write_all(&at.to_le_bytes())?;
    w.write_all(MAGIC)?;
    w.flush()
}

/// Names must stay inside the game's folder.
fn tame(name: &str) -> bool {
    !name.is_empty() && !name.contains(['\\', ':']) && Path::new(name).components().all(|c| matches!(c, Component::Normal(_)))
}

impl Payload {
    /// None when the program carries nothing.
    pub fn open(file: &Path) -> io::Result<Option<Payload>> {
        let mut f = File::open(file)?;
        let len = f.metadata()?.len();
        if len < 16 {
            return Ok(None);
        }
        let mut end = [0; 16];
        f.seek(SeekFrom::End(-16))?;
        f.read_exact(&mut end)?;
        if &end[8..] != MAGIC {
            return Ok(None);
        }
        let start = u64::from_le_bytes(end[..8].try_into().unwrap());
        if start >= len {
            return Err(bad("the installer is damaged; download or copy it again"));
        }
        f.seek(SeekFrom::Start(start))?;
        let mut text = vec![0; (len - 16 - start) as usize];
        f.read_exact(&mut text)?;
        let text = String::from_utf8(text).map_err(|_| bad("the installer is damaged"))?;
        let mut lines = text.lines();
        let stub = lines.next().and_then(|l| l.strip_prefix("stub ")).and_then(|n| n.parse().ok()).ok_or_else(|| bad("the installer is damaged"))?;
        let item = |l: &str| -> Option<Item> {
            let mut p = l.splitn(5, ' ');
            let mut n = || p.next()?.parse::<u64>().ok();
            let (at, packed, size) = (n()?, n()?, n()?);
            let (sum, name) = (p.next()?.to_string(), p.next()?.to_string());
            (tame(&name) && at + packed <= start).then_some(Item { name, size, at, packed, sum })
        };
        let items = lines.map(|l| item(l).ok_or_else(|| bad("the installer is damaged"))).collect::<io::Result<_>>()?;
        Ok(Some(Payload { file: file.into(), stub, items }))
    }
    /// Unpacks and checks one file.
    pub fn read(&self, i: &Item) -> io::Result<Vec<u8>> {
        let mut f = File::open(&self.file)?;
        f.seek(SeekFrom::Start(i.at))?;
        let mut data = Vec::with_capacity(i.size as usize);
        DeflateDecoder::new(f.take(i.packed)).take(i.size + 1).read_to_end(&mut data)?;
        if hex(&Sha256::digest(&data)) != i.sum {
            return Err(bad(format!("{} is damaged in the installer; copy the installer again", i.name)));
        }
        Ok(data)
    }
}

/// Puts a file in place whole or not at all, also over a program that is running.
fn put(to: &Path, data: &[u8], run: bool) -> io::Result<()> {
    let side = to.with_extension("new~");
    std::fs::write(&side, data)?;
    #[cfg(unix)]
    if run {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&side, std::fs::Permissions::from_mode(0o755))?;
    }
    let _ = run;
    std::fs::rename(&side, to).inspect_err(|_| {
        let _ = std::fs::remove_file(&side);
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Links {
    pub menu: bool,
    pub desktop: bool,
}

/// What the player chose.
#[derive(Clone, Debug)]
pub struct Plan {
    pub disc: PathBuf,
    /// Enlarged and redrawn pictures instead of the original's own.
    pub remake: bool,
    pub dir: PathBuf,
    pub links: Links,
}

/// Makes the game's data from the disc and installs it with the program. Until the data is ready, nothing that is
/// already in the folder changes.
pub fn install(p: &Payload, plan: &Plan, tell: tools::Tell) -> io::Result<()> {
    let dir = &plan.dir;
    if !dir.is_absolute() {
        return Err(bad("the folder must be a full path"));
    }
    tell(0.0, "Reading the disc");
    let disc = Disc::open(&plan.disc).map_err(bad)?;
    let new = !dir.exists();
    let work = dir.join("setup.tmp");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| bad(format!("{}: {e}", work.display())))?;
    let made = work.join("data");
    let part = if plan.remake { 0.95 } else { 0.7 };
    let go = || {
        if plan.remake {
            tools::remake(&disc, &work, &made, &|k, s| tell(k * part, s)).map_err(bad)?;
        } else {
            remaster::minimal(&disc, &made, &|k| {
                tell(k * part, "Copying the original's pictures");
            })
            .map_err(bad)?;
        }
        if !tell(part, "") {
            return Err(bad(tools::STOPPED));
        }
        let mut files = Vec::new();
        remaster::files(&made, "data/", &mut files);
        place(p, &files, dir, plan.links, &|k, s| {
            tell(part + k * (1.0 - part), s);
        })
    };
    let r = go();
    let _ = std::fs::remove_dir_all(&work);
    if r.is_err() && new {
        // Goes only if it is empty.
        let _ = std::fs::remove_dir(dir);
    }
    r
}

/// Puts the carried files and the `made` ones in place. `tell` hears how much of the whole is done and what comes next.
fn place(p: &Payload, made: &[(String, PathBuf)], dir: &Path, links: Links, tell: &dyn Fn(f32, &str)) -> io::Result<()> {
    let why = |what: &Path| {
        let what = what.display().to_string();
        move |e: io::Error| bad(format!("{what}: {e}"))
    };
    std::fs::create_dir_all(dir).map_err(why(dir))?;
    // What an earlier version put here and this one no longer has goes away at the end.
    let old = listed(dir);
    let items: Vec<&Item> = p.items.iter().filter(|i| !i.name.starts_with("looks/")).collect();
    let size = |f: &Path| std::fs::metadata(f).map_or(0, |m| m.len());
    let total = items.iter().map(|i| i.size).sum::<u64>() + made.iter().map(|m| size(&m.1)).sum::<u64>();
    let mut done = 0;
    let mut list = Vec::new();
    // The list is written first, so that a broken installation can be removed too.
    let save = |list: &[String]| std::fs::write(dir.join(LIST), list.join("\n") + "\n");
    for n in items.iter().map(|i| &i.name).chain(made.iter().map(|m| &m.0)) {
        list.push(format!("file {n}"));
    }
    list.push(format!("file {REMOVER}"));
    let mut both = list.clone();
    both.extend(old.iter().filter(|l| !list.contains(l)).cloned());
    save(&both).map_err(why(dir))?;
    for (name, from) in made {
        let to = dir.join(name);
        tell(done as f32 / total.max(1) as f32, name);
        done += size(from);
        std::fs::create_dir_all(to.parent().unwrap()).and_then(|_| std::fs::rename(from, &to)).map_err(why(&to))?;
    }
    for i in items {
        tell(done as f32 / total.max(1) as f32, &i.name);
        let to = dir.join(&i.name);
        std::fs::create_dir_all(to.parent().unwrap()).map_err(why(&to))?;
        put(&to, &p.read(i)?, i.name == GAME).map_err(why(&to))?;
        done += i.size;
    }
    tell(1.0, REMOVER);
    let mut stub = vec![0; p.stub as usize];
    File::open(&p.file)?.read_exact(&mut stub)?;
    put(&dir.join(REMOVER), &stub, true).map_err(why(&dir.join(REMOVER)))?;
    for l in system::links(dir, links)? {
        list.push(format!("link {}", l.display()));
    }
    for l in old.iter().filter(|l| !list.contains(l)) {
        take(dir, l);
    }
    save(&list).map_err(why(dir))?;
    system::register(dir, total);
    Ok(())
}

fn listed(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join(LIST)).unwrap_or_default().lines().map(String::from).collect()
}
pub fn installed(dir: &Path) -> bool {
    !listed(dir).is_empty()
}

/// Removes one thing from the list, and the folders it leaves empty.
fn take(dir: &Path, line: &str) {
    if let Some(n) = line.strip_prefix("file ").filter(|n| tame(n)) {
        let _ = std::fs::remove_file(dir.join(n));
        let mut up = Path::new(n).parent();
        while let Some(u) = up.filter(|u| !u.as_os_str().is_empty()) {
            let _ = std::fs::remove_dir(dir.join(u));
            up = u.parent();
        }
    } else if let Some(l) = line.strip_prefix("link ") {
        let _ = std::fs::remove_file(l);
    }
}

/// Takes away what `install` put in `dir` and nothing else. Progress goes only when asked for.
pub fn remove(dir: &Path, progress: bool, tell: &dyn Fn(f32, &str)) -> io::Result<()> {
    let list = listed(dir);
    if list.is_empty() {
        return Err(bad(format!("Trickshot is not installed in {}", dir.display())));
    }
    for (n, l) in list.iter().enumerate() {
        tell(n as f32 / list.len() as f32, l.split_once(' ').map_or("", |l| l.1));
        // Windows cannot delete a program that is running; that one goes last, from outside.
        if !(cfg!(windows) && l == &format!("file {REMOVER}")) {
            take(dir, l);
        }
    }
    if progress {
        if let Some(h) = home() {
            for i in 0..8 {
                let _ = std::fs::remove_file(h.join(format!("member{i}.txt")));
            }
            for n in ["current.txt", "speedball.txt", "breaks.txt", "nodes.txt"] {
                let _ = std::fs::remove_file(h.join(n));
            }
            for i in 0..100 {
                let _ = std::fs::remove_file(h.join("shots").join(format!("shot{i}.txt")));
            }
            let _ = std::fs::remove_dir(h.join("shots"));
            if h != dir {
                let _ = std::fs::remove_dir(h);
            }
        }
    }
    std::fs::remove_file(dir.join(LIST))?;
    system::unregister();
    let _ = std::fs::remove_dir(dir);
    Ok(())
}

/// The uninstaller's very last act, just before it ends: on Windows its own file can go only after that.
pub fn vanish(dir: &Path) {
    if !installed(dir) {
        system::vanish(dir);
    }
}

fn var(n: &str) -> Option<PathBuf> {
    std::env::var_os(n).filter(|d| !d.is_empty()).map(PathBuf::from)
}
/// Where the game keeps progress.
pub fn home() -> Option<PathBuf> {
    if cfg!(windows) {
        Some(var("APPDATA")?.join("Trickshot"))
    } else {
        Some(var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))?.join("trickshot"))
    }
}
/// Where the installer offers to put the game; no administrator needed.
pub fn usual() -> PathBuf {
    if cfg!(windows) {
        var("LOCALAPPDATA").unwrap_or_else(|| "C:\\".into()).join("Programs").join("Trickshot")
    } else {
        home().unwrap_or_else(|| "/tmp/trickshot".into())
    }
}
/// The folder as typed, with ~ meaning the home folder.
pub fn typed(s: &str) -> PathBuf {
    let s = s.trim();
    match (s.strip_prefix("~/"), var("HOME")) {
        (Some(rest), Some(h)) if !cfg!(windows) => h.join(rest),
        _ => s.into(),
    }
}

#[cfg(not(windows))]
mod system {
    use super::*;
    use std::process::Command;

    /// A path inside the quotes of an Exec line.
    fn quoted(p: &Path) -> String {
        let mut s = String::new();
        for c in p.display().to_string().chars() {
            match c {
                // A backslash is read twice: once by the file's own rules, once by Exec's.
                '"' | '`' | '$' => s.extend(['\\', '\\', c]),
                '\\' => s.push_str("\\\\\\\\"),
                '%' => s.push_str("%%"),
                c => s.push(c),
            }
        }
        s
    }
    pub fn links(dir: &Path, l: Links) -> io::Result<Vec<PathBuf>> {
        let share = home().and_then(|h| h.parent().map(Path::to_path_buf)).ok_or_else(|| bad("no home folder"))?;
        let icon = dir.join("icon.png");
        let entry = |name: &str, comment: &str, exec: String, more: &str| {
            format!(
                "[Desktop Entry]\nType=Application\nName={name}\nComment={comment}\nExec={exec}\nIcon={}\nCategories=Game;SportsGame;\nStartupWMClass=trickshot\n{more}",
                icon.display()
            )
        };
        let game = entry("Trickshot", "Pool and snooker in the Trickshot club", format!("\"{}\"", quoted(&dir.join(GAME))), "Comment[sr]=Bilijar i snuker u klubu Trickshot\nActions=remove;\n");
        let game = format!("{game}\n[Desktop Action remove]\nName=Uninstall Trickshot\nName[sr]=Ukloni Trickshot\nExec=\"{}\"\n", quoted(&dir.join(REMOVER)));
        let mut made = Vec::new();
        if l.menu {
            let apps = share.join("applications");
            std::fs::create_dir_all(&apps)?;
            put(&apps.join("trickshot.desktop"), game.as_bytes(), false)?;
            made.push(apps.join("trickshot.desktop"));
        }
        if l.desktop {
            let out = Command::new("xdg-user-dir").arg("DESKTOP").output().ok();
            let desk = out.and_then(|o| String::from_utf8(o.stdout).ok()).map(|s| PathBuf::from(s.trim())).filter(|d| d.is_absolute());
            let desk = desk.or_else(|| Some(var("HOME")?.join("Desktop")));
            // xdg-user-dir names the home folder itself when there is no desktop folder.
            if let Some(d) = desk.filter(|d| d.is_dir() && Some(d) != var("HOME").as_ref()) {
                put(&d.join("trickshot.desktop"), game.as_bytes(), true)?;
                made.push(d.join("trickshot.desktop"));
            }
        }
        Ok(made)
    }
    pub fn register(_: &Path, _: u64) {}
    pub fn unregister() {}
    pub fn vanish(_: &Path) {}
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::{ffi::OsStrExt, process::CommandExt};
    use std::process::Command;

    const HIDDEN: u32 = 0x0800_0000;
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Trickshot";
    type Obj = *mut *const *const c_void;
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    const COM: [u8; 8] = [0xc0, 0, 0, 0, 0, 0, 0, 0x46];

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(p: *const c_void, how: u32) -> i32;
        fn CoCreateInstance(class: *const Guid, outer: *const c_void, how: u32, iid: *const Guid, out: *mut Obj) -> i32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHGetFolderPathW(w: *const c_void, id: i32, token: *const c_void, flags: u32, out: *mut u16) -> i32;
    }

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain([0]).collect()
    }
    fn folder(id: i32) -> io::Result<PathBuf> {
        let mut b = [0u16; 260];
        // SAFETY: the buffer has the MAX_PATH characters the call asks for.
        if unsafe { SHGetFolderPathW(std::ptr::null(), id | 0x8000, std::ptr::null(), 0, b.as_mut_ptr()) } != 0 {
            return Err(bad("Windows did not say where shortcuts go"));
        }
        let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
        Ok(PathBuf::from(String::from_utf16_lossy(&b[..n])))
    }

    /// Writes a .lnk through the shell's own IShellLinkW and IPersistFile.
    fn shortcut(at: &Path, to: &Path, dir: &Path) -> io::Result<()> {
        let link = Guid(0x0002_1401, 0, 0, COM);
        let ilink = Guid(0x0002_14f9, 0, 0, COM);
        let ifile = Guid(0x0000_010b, 0, 0, COM);
        let ok = |r: i32| if r < 0 { Err(bad(format!("the shortcut {} could not be made ({r:#x})", at.display()))) } else { Ok(()) };
        // SAFETY: the numbers are the fixed places of these methods in the two interfaces' tables; every string is
        // ended by a zero and outlives its call.
        unsafe {
            let method = |o: Obj, n: usize| *(*o).add(n);
            let release = |o: Obj| std::mem::transmute::<_, extern "system" fn(Obj) -> u32>(method(o, 2))(o);
            CoInitializeEx(std::ptr::null(), 2);
            let mut l: Obj = std::ptr::null_mut();
            ok(CoCreateInstance(&link, std::ptr::null(), 1, &ilink, &mut l))?;
            let text = |n: usize, s: &[u16]| ok(std::mem::transmute::<_, extern "system" fn(Obj, *const u16) -> i32>(method(l, n))(l, s.as_ptr()));
            let set = text(20, &wide(to)).and_then(|_| text(9, &wide(dir))).and_then(|_| text(7, &wide(Path::new("Pool and snooker in the Trickshot club"))));
            let mut f: Obj = std::ptr::null_mut();
            let r = set.and_then(|_| ok(std::mem::transmute::<_, extern "system" fn(Obj, *const Guid, *mut Obj) -> i32>(method(l, 0))(l, &ifile, &mut f)));
            let r = r.and_then(|_| {
                let r = ok(std::mem::transmute::<_, extern "system" fn(Obj, *const u16, i32) -> i32>(method(f, 6))(f, wide(at).as_ptr(), 1));
                release(f);
                r
            });
            release(l);
            r
        }
    }
    pub fn links(dir: &Path, l: Links) -> io::Result<Vec<PathBuf>> {
        let mut made = Vec::new();
        for (on, id) in [(l.menu, 0x02), (l.desktop, 0x10)] {
            if on {
                let at = folder(id)?.join("Trickshot.lnk");
                std::fs::create_dir_all(at.parent().unwrap())?;
                shortcut(&at, &dir.join(GAME), dir)?;
                made.push(at);
            }
        }
        Ok(made)
    }
    /// Lists the game under Settings > Apps.
    pub fn register(dir: &Path, size: u64) {
        let s = |p: PathBuf| p.display().to_string();
        let rows = [
            ("DisplayName", "REG_SZ", "Trickshot".to_string()),
            ("DisplayVersion", "REG_SZ", env!("CARGO_PKG_VERSION").into()),
            ("DisplayIcon", "REG_SZ", s(dir.join(GAME))),
            ("InstallLocation", "REG_SZ", s(dir.into())),
            ("UninstallString", "REG_SZ", format!("\"{}\"", s(dir.join(REMOVER)))),
            ("EstimatedSize", "REG_DWORD", (size / 1024).to_string()),
            ("NoModify", "REG_DWORD", "1".into()),
            ("NoRepair", "REG_DWORD", "1".into()),
        ];
        for (n, t, v) in rows {
            let _ = Command::new("reg").args(["add", KEY, "/v", n, "/t", t, "/d", &v, "/f"]).creation_flags(HIDDEN).status();
        }
    }
    pub fn unregister() {
        let _ = Command::new("reg").args(["delete", KEY, "/f"]).creation_flags(HIDDEN).status();
    }
    pub fn vanish(dir: &Path) {
        // Once this program has ended: delete it, then its folder if nothing else is in there.
        let line = format!("/d /c \"ping -n 4 127.0.0.1 >nul & del /q \"{}\" & rmdir \"{}\"\"", dir.join(REMOVER).display(), dir.display());
        let _ = Command::new("cmd").raw_arg(line).current_dir(std::env::temp_dir()).creation_flags(HIDDEN).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_everything_in_place_and_takes_only_that_away() {
        let t = std::env::temp_dir().join(format!("trickshot-setup-test-{}", std::process::id()));
        let (from, dir, out) = (t.join("from"), t.join("game"), t.join("setup"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(t.join("stub"), b"program").unwrap();
        let noise: Vec<u8> = (0..70_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        std::fs::write(from.join("a"), &noise).unwrap();
        std::fs::write(from.join("b"), b"").unwrap();
        pack(&t.join("stub"), &[(GAME.into(), from.join("a")), ("data/x/b".into(), from.join("b"))], &out).unwrap();
        let none = Links { menu: false, desktop: false };
        let p = Payload::open(&out).unwrap().unwrap();
        std::fs::write(from.join("c"), b"made").unwrap();
        place(&p, &[("data/c".into(), from.join("c"))], &dir, none, &|_, _| {}).unwrap();
        assert_eq!(std::fs::read(dir.join("data/c")).unwrap(), b"made");
        assert_eq!(std::fs::read(dir.join(GAME)).unwrap(), noise);
        assert_eq!(std::fs::read(dir.join(REMOVER)).unwrap(), b"program");
        assert!(Payload::open(&dir.join(REMOVER)).unwrap().is_none());
        // A newer version without b, beside a file of the player's own.
        std::fs::write(dir.join("mine.txt"), b"keep").unwrap();
        pack(&t.join("stub"), &[(GAME.into(), from.join("a"))], &out).unwrap();
        place(&Payload::open(&out).unwrap().unwrap(), &[], &dir, none, &|_, _| {}).unwrap();
        assert!(!dir.join("data").exists());
        // One wrong byte is noticed.
        let mut b = std::fs::read(&out).unwrap();
        b[500] ^= 1;
        std::fs::write(&out, b).unwrap();
        assert!(place(&Payload::open(&out).unwrap().unwrap(), &[], &t.join("other"), none, &|_, _| {}).is_err());
        if cfg!(not(windows)) {
            remove(&dir, false, &|_, _| {}).unwrap();
            assert_eq!(std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect::<Vec<_>>(), ["mine.txt"]);
        }
        assert!(remove(&dir, false, &|_, _| {}).is_err());
        std::fs::remove_dir_all(&t).unwrap();
        for n in ["../x", "/etc/x", "a\\b", "C:x", ""] {
            assert!(!tame(n), "{n}");
        }
    }
}
