//! The installer's wizard, after the original's: welcome, notice, disc, edition, folder, shortcuts, copying, done.
//! The same program without files at its end is the uninstaller.
#![cfg_attr(windows, windows_subsystem = "windows")]
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use trickshot::{disc, gfx::*, setup::*, ui::*, window::Shown};
use winit::application::ApplicationHandler;
use winit::event::*;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as K, NamedKey};
use winit::window::WindowId;

const NOTICE: [&str; 4] = [
    "Trickshot (C) Bulldog Interactive. Published under licence by Phoenix Games. All rights reserved.",
    "This is an unofficial remaster for Linux and Windows. It is not made or supported by the original authors.",
    "Setup contains no pictures, sounds or texts of the original. It makes them on your computer from your own copy of the game. They are for your personal use: do not pass them on.",
    "The software comes as it is, without any warranty.",
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Welcome,
    Notice,
    Disc,
    Edition,
    Folder,
    Links,
    Ready,
    Work,
    Done,
    /// The uninstaller's question.
    Remove,
    Gone,
    Failed,
}

#[derive(Default)]
struct Work {
    part: f32,
    what: String,
    stop: bool,
    end: Option<Result<(), String>>,
}

/// What is known about the disc: the path it was looked at, and what was found there.
#[derive(Default)]
struct Look {
    path: String,
    busy: bool,
    found: Option<Result<(), String>>,
    /// A path the player picked in a window or that was found by itself.
    offer: Option<String>,
}

struct Wizard {
    page: Page,
    disc: String,
    look: Arc<Mutex<Look>>,
    remake: bool,
    payload: Option<Arc<Payload>>,
    dir: String,
    agreed: bool,
    links: Links,
    start: bool,
    progress: bool,
    work: Arc<Mutex<Work>>,
    quit: bool,
    asking: bool,
}

impl Wizard {
    fn new(payload: Option<Payload>, dir: PathBuf) -> Self {
        Wizard {
            page: if payload.is_some() { Page::Welcome } else { Page::Remove },
            disc: String::new(),
            look: Default::default(),
            remake: true,
            payload: payload.map(Arc::new),
            dir: dir.display().to_string(),
            agreed: false,
            links: Links { menu: true, desktop: true },
            start: true,
            progress: false,
            work: Default::default(),
            quit: false,
            asking: false,
        }
    }

    fn begin(&mut self) {
        self.page = Page::Work;
        *self.work.lock().unwrap() = Work::default();
        let (work, payload, progress) = (self.work.clone(), self.payload.clone(), self.progress);
        let plan = Plan { disc: typed(&self.disc), remake: self.remake, dir: typed(&self.dir), links: self.links };
        std::thread::spawn(move || {
            let tell = |part: f32, what: &str| {
                let mut w = work.lock().unwrap();
                (w.part, w.what) = (part, what.into());
                !w.stop
            };
            let r = match payload {
                Some(p) => install(&p, &plan, &tell),
                None => remove(&plan.dir, progress, &|k, s| {
                    tell(k, s);
                }),
            };
            work.lock().unwrap().end = Some(r.map_err(|e| e.to_string()));
        });
    }

    /// Looks for the disc where it often is.
    fn search(&self) {
        let look = self.look.clone();
        look.lock().unwrap().busy = true;
        std::thread::spawn(move || {
            let p = disc::find();
            let mut l = look.lock().unwrap();
            (l.offer, l.busy) = (p.map(|p| p.display().to_string()), false);
        });
    }
    /// Opens the system's own window for choosing a file.
    fn browse(&self) {
        let look = self.look.clone();
        look.lock().unwrap().busy = true;
        std::thread::spawn(move || {
            let p = choose();
            let mut l = look.lock().unwrap();
            (l.offer, l.busy) = (p, false);
        });
    }
    /// Reads what is at the typed path, once for every new path.
    fn check(&mut self) -> Option<Result<(), String>> {
        let mut l = self.look.lock().unwrap();
        if let Some(p) = l.offer.take() {
            self.disc = p;
        }
        if l.path != self.disc && !l.busy {
            (l.path, l.found) = (self.disc.clone(), None);
            let p = typed(&self.disc);
            if p.is_absolute() && p.exists() {
                l.busy = true;
                let look = self.look.clone();
                std::thread::spawn(move || {
                    let r = disc::Disc::open(&p).map(|_| ());
                    let mut l = look.lock().unwrap();
                    (l.found, l.busy) = (Some(r), false);
                });
            }
        }
        if l.path == self.disc { l.found.clone() } else { None }
    }

    /// A line for typing a path. A long one shows its end, where the typing is.
    fn path(ui: &mut Ui, y: f32, s: &mut String) {
        let mut from = 0;
        while ui.c.width(Font::Small, &s[from..]) > 325.0 {
            from += s[from..].chars().next().map_or(1, char::len_utf8);
        }
        let mut tail = s[from..].to_string();
        ui.entry([330.0, y, 352.0, 22.0], &mut tail, 400, true);
        s.truncate(from);
        s.push_str(&tail);
    }

    fn tick(ui: &mut Ui, y: f32, s: &str, on: &mut bool) {
        ui.c.round([330.0, y, 15.0, 15.0], 3.0, argb(0xff101018), argb(0xff202030));
        ui.c.frame([330.0, y, 15.0, 15.0], 3.0, 1.2, WHITE, GREY);
        if *on {
            ui.c.round([333.5, y + 3.5, 8.0, 8.0], 2.0, WHITE, VIOLET);
        }
        ui.small(353.0, y + 1.0, s, WHITE);
        let w = ui.c.width(Font::Small, s) + 30.0;
        if ui.clicked([328.0, y - 2.0, w, 19.0]) {
            *on = !*on;
        }
    }

    fn text(ui: &mut Ui, y: &mut f32, s: &str) {
        for l in ui.c.wrap(Font::Small, s, 350.0) {
            ui.small(330.0, *y, &l, argb(0xffe8e8f0));
            *y += 15.0;
        }
        *y += 8.0;
    }

    fn frame(&mut self, c: &mut Canvas, i: &Input) {
        c.clear();
        (c.w, c.stretch) = (W43, false);
        let mut sounds = Vec::new();
        let ui = &mut Ui { c, i, sounds: &mut sounds };
        ui.c.menu();
        let t = ui.c.tex("splash");
        ui.c.image(t, Blend::Over, [0.0, 0.0, 800.0, 600.0], [0.005, 0.005, 0.995, 0.995], WHITE);
        // The dialog: a strip of the picture on the left, as in the original's wizard.
        let at = [100.0, 150.0, 600.0, 390.0];
        ui.c.round([106.0, 158.0, 600.0, 390.0], 9.0, [0.0, 0.0, 0.0, 0.5], [0.0, 0.0, 0.0, 0.5]);
        ui.c.round(at, 8.0, argb(0xf418142a), argb(0xf4080610));
        ui.c.image(t, Blend::Over, [112.0, 162.0, 200.0, 312.0], [0.36, 0.42, 0.61, 0.95], WHITE);
        ui.c.frame([112.0, 162.0, 200.0, 312.0], 2.0, 1.0, GREY, GREY);
        ui.c.frame(at, 8.0, 2.5, WHITE, GREY);
        ui.c.rect([112.0, 485.0, 576.0, 1.0], GREY);
        let mut y = 212.0;
        let update = installed(&typed(&self.dir));
        let title = match self.page {
            Page::Welcome => "Welcome",
            Page::Notice => "Please Read",
            Page::Folder => "Choose Folder",
            Page::Links => "Shortcuts",
            Page::Disc => "Original Game",
            Page::Edition => "Choose Edition",
            Page::Ready => "Ready to Install",
            Page::Work => if self.payload.is_some() { "Installing" } else { "Uninstalling" },
            Page::Done => "Installed",
            Page::Remove => "Uninstall",
            Page::Gone => "Uninstalled",
            Page::Failed => "Not Finished",
        };
        ui.c.glow(Font::Large, Align::Left, 328.0, 168.0, title, WHITE, VIOLET);
        // Back, Next and Cancel: label and whether it can be pressed.
        let (mut back, mut next, mut cancel) = (None, None, Some("Cancel"));
        let mut ready = true;
        match self.page {
            Page::Welcome => {
                Self::text(ui, &mut y, &format!("This will install Trickshot {} on your computer.", env!("CARGO_PKG_VERSION")));
                Self::text(ui, &mut y, "Pool, snooker, tournaments and chat rooms of the original, on any screen, and now with friends over the internet.");
                Self::text(ui, &mut y, "Close the game before you continue, if it is running. Click Next to go on.");
                next = Some(("Next", Page::Notice));
            }
            Page::Notice => {
                for n in NOTICE {
                    Self::text(ui, &mut y, n);
                }
                Self::tick(ui, 448.0, "I have read this and agree", &mut self.agreed);
                (back, next, ready) = (Some(Page::Welcome), Some(("Next", Page::Disc)), self.agreed);
            }
            Page::Disc => {
                Self::text(ui, &mut y, "Where is your copy of the original Trickshot? It can be a disc image (.iso), Trickshot.exe on the disc, or the folder where the original is installed.");
                Self::path(ui, y, &mut self.disc);
                y += 34.0;
                if ui.button([330.0, y, 90.0, 20.0], "Browse...", false, true) {
                    self.browse();
                }
                if ui.button([428.0, y, 90.0, 20.0], "Find it", false, true) {
                    self.search();
                }
                y += 36.0;
                let found = self.check();
                let busy = self.look.lock().unwrap().busy;
                let say = match &found {
                    _ if busy => "Looking...",
                    Some(Ok(())) => "Trickshot is here. Click Next to go on.",
                    Some(Err(e)) => e,
                    None if self.disc.is_empty() => "Setup did not find it by itself. Insert the disc or show where it is.",
                    None => "There is nothing at this place.",
                };
                Self::text(ui, &mut y, say);
                (back, next, ready) = (Some(Page::Notice), Some(("Next", Page::Edition)), found == Some(Ok(())) && !busy);
            }
            Page::Edition => {
                Self::text(ui, &mut y, "How should the game look?");
                let (mut a, mut b) = (self.remake, !self.remake);
                Self::tick(ui, y, "Remake", &mut a);
                y += 21.0;
                Self::text(ui, &mut y, "Pictures enlarged four times and cleaned, for today's screens. Setup downloads the free upscaler and two models of the Upscayl project (47 MB, AGPL-3.0), works for a few minutes, and deletes them again. Needs the internet and a graphics card with Vulkan.");
                Self::tick(ui, y, "Minimal", &mut b);
                y += 21.0;
                Self::text(ui, &mut y, "The original pictures exactly as they are on the disc. Ready in a few seconds, without the internet.");
                Self::text(ui, &mut y, "Both have the same games, screens and options.");
                if a != self.remake || b == self.remake {
                    self.remake = !self.remake;
                }
                (back, next) = (Some(Page::Disc), Some(("Next", Page::Folder)));
            }
            Page::Folder => {
                Self::text(ui, &mut y, "Setup will install Trickshot in this folder. Click it to type another one.");
                Self::path(ui, y, &mut self.dir);
                y += 34.0;
                if ui.button([330.0, y, 90.0, 20.0], "Usual folder", false, true) {
                    self.dir = usual().display().to_string();
                }
                y += 36.0;
                let need = if self.remake { "110 MB, and 200 MB more while it works" } else { "35 MB" };
                Self::text(ui, &mut y, &format!("Space needed: {need}. No administrator rights are needed."));
                if update {
                    Self::text(ui, &mut y, "Trickshot is already in this folder. It will be updated; your progress stays.");
                }
                ready = typed(&self.dir).is_absolute();
                if !ready {
                    Self::text(ui, &mut y, "This is not a full path.");
                }
                (back, next) = (Some(Page::Edition), Some(("Next", Page::Links)));
            }
            Page::Links => {
                Self::text(ui, &mut y, "Where should there be a way to start the game?");
                let menu = if cfg!(windows) { "Start menu" } else { "Application menu" };
                Self::tick(ui, y + 6.0, menu, &mut self.links.menu);
                Self::tick(ui, y + 34.0, "Desktop", &mut self.links.desktop);
                (back, next) = (Some(Page::Folder), Some(("Next", Page::Ready)));
            }
            Page::Ready => {
                Self::text(ui, &mut y, if update { "Trickshot will be updated in:" } else { "Trickshot will be installed in:" });
                Self::text(ui, &mut y, &typed(&self.dir).display().to_string().replace(['/', '\\'], &format!("{} ", std::path::MAIN_SEPARATOR)));
                let l = match self.links {
                    Links { menu: true, desktop: true } => "With shortcuts in the menu and on the desktop.",
                    Links { menu: true, .. } => "With a shortcut in the menu.",
                    Links { desktop: true, .. } => "With a shortcut on the desktop.",
                    _ => "Without shortcuts.",
                };
                Self::text(ui, &mut y, l);
                Self::text(ui, &mut y, if self.remake { "Edition: Remake. This takes a few minutes, up to half an hour on a slow graphics card." } else { "Edition: Minimal." });
                Self::text(ui, &mut y, "Click Install to begin, or Back to change something.");
                (back, next) = (Some(Page::Links), Some(("Install", Page::Work)));
            }
            Page::Work => {
                let w = self.work.lock().unwrap();
                let say = match (&self.payload, self.remake) {
                    (None, _) => "Removing files.",
                    (_, true) => "Making the pictures. You can use the computer for other things meanwhile.",
                    _ => "Copying files. This takes a moment.",
                };
                Self::text(ui, &mut y, say);
                ui.panel([330.0, 270.0, 352.0, 24.0]);
                ui.c.gradient(Blend::Over, [335.0, 275.0, 342.0 * w.part, 14.0], argb(0xff9478ff), argb(0xff6a48e8));
                ui.centre(Font::Small, 506.0, 276.0, &format!("{:.0}%", w.part * 100.0), WHITE);
                ui.small(330.0, 304.0, &w.what, GREY);
                match &w.end {
                    Some(Ok(())) => self.page = if self.payload.is_some() { Page::Done } else { Page::Gone },
                    Some(Err(_)) => self.page = Page::Failed,
                    None => {}
                }
                cancel = (self.payload.is_some() && !w.stop).then_some("Stop");
            }
            Page::Done => {
                Self::text(ui, &mut y, "Trickshot is on your computer. Have fun at the table!");
                Self::text(ui, &mut y, if cfg!(windows) { "To remove it later, use Settings > Apps." } else { "To remove it later, right-click it in the menu, or start \"uninstall\" in its folder." });
                Self::tick(ui, y + 6.0, "Start Trickshot now", &mut self.start);
                (next, cancel) = (Some(("Finish", Page::Done)), None);
            }
            Page::Remove => {
                if update {
                    Self::text(ui, &mut y, "Trickshot will be removed from:");
                    Self::text(ui, &mut y, &self.dir.replace(['/', '\\'], &format!("{} ", std::path::MAIN_SEPARATOR)));
                    Self::text(ui, &mut y, "Your progress stays, in case you come back, unless you choose otherwise:");
                    Self::tick(ui, y + 4.0, "Also delete my progress and settings", &mut self.progress);
                } else {
                    Self::text(ui, &mut y, "Trickshot is not installed in the folder of this program.");
                }
                (next, ready) = (Some(("Uninstall", Page::Work)), update);
            }
            Page::Gone => {
                Self::text(ui, &mut y, "Trickshot was removed from your computer.");
                (next, cancel) = (Some(("Finish", Page::Gone)), None);
            }
            Page::Failed => {
                let why = match &self.work.lock().unwrap().end {
                    Some(Err(e)) => e.clone(),
                    _ => String::new(),
                };
                if why == trickshot::tools::STOPPED {
                    Self::text(ui, &mut y, "Setup was stopped. Nothing on your computer was changed.");
                } else {
                    Self::text(ui, &mut y, "Something went wrong:");
                    Self::text(ui, &mut y, &why);
                    Self::text(ui, &mut y, "If the game is running, close it and try again.");
                }
                let first = if self.payload.is_some() { Page::Edition } else { Page::Remove };
                (back, cancel) = (Some(first), Some("Close"));
            }
        }
        if self.asking {
            ui.panel([250.0, 290.0, 300.0, 100.0]);
            ui.centre(Font::Medium, 400.0, 308.0, "Leave Setup?", WHITE);
            if ui.button([275.0, 348.0, 120.0, 24.0], "Leave", true, true) {
                self.quit = true;
            }
            if ui.button([405.0, 348.0, 120.0, 24.0], "Stay", false, true) || ui.key(Key::Esc) {
                self.asking = false;
            }
        } else {
            if let Some(b) = back {
                if ui.button([380.0, 498.0, 95.0, 26.0], "< Back", false, true) {
                    self.page = b;
                }
            }
            if let Some((l, p)) = next {
                if ui.button([480.0, 498.0, 95.0, 26.0], l, ready, ready) || ready && ui.key(Key::Enter) {
                    match (self.page, p) {
                        (Page::Done, _) => {
                            self.quit = true;
                            if self.start {
                                let dir = typed(&self.dir);
                                let _ = std::process::Command::new(dir.join(GAME)).current_dir(&dir).spawn();
                            }
                        }
                        (Page::Gone, _) => self.quit = true,
                        (_, Page::Work) => self.begin(),
                        _ => self.page = p,
                    }
                }
            }
            if let Some(l) = cancel {
                if ui.button([590.0, 498.0, 95.0, 26.0], l, false, true) || ui.key(Key::Esc) {
                    match self.page {
                        Page::Work => self.work.lock().unwrap().stop = true,
                        Page::Failed => self.quit = true,
                        _ => self.asking = true,
                    }
                }
            }
        }
        ui.c.whole();
    }
}

struct Main {
    w: Wizard,
    looks: PathBuf,
    canvas: Canvas,
    shown: Option<Shown>,
    input: Input,
    next: Instant,
}

impl ApplicationHandler for Main {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.shown.is_none() {
            let title = if self.w.payload.is_some() { "Trickshot Setup" } else { "Uninstall Trickshot" };
            match Shown::open(el, &self.looks, title, [960, 720], false, false) {
                Ok(s) => self.shown = Some(s),
                Err(e) => {
                    eprintln!("setup: {e}\nIt also works without a window: setup --silent [--dir FOLDER]");
                    el.exit();
                }
            }
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        match e {
            WindowEvent::CloseRequested => match self.w.page {
                Page::Work => {}
                Page::Done | Page::Gone | Page::Failed => el.exit(),
                _ => self.w.asking = true,
            },
            WindowEvent::DroppedFile(p) if self.w.page == Page::Disc => self.w.disc = p.display().to_string(),
            WindowEvent::Resized(s) => {
                if let Some(w) = &mut self.shown {
                    w.resize(s.width, s.height);
                }
            }
            WindowEvent::CursorMoved { position: p, .. } => {
                if let Some(s) = &self.shown {
                    let [ox, oy, kx, ky] = self.canvas.fit([s.config.width, s.config.height]);
                    self.input.mouse = [(p.x as f32 - ox) / kx, (p.y as f32 - oy) / ky];
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.input.hit[0] |= state == ElementState::Pressed;
                self.input.down[0] = state == ElementState::Pressed;
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => match &event.logical_key {
                K::Named(NamedKey::Escape) => self.input.keys.push(Key::Esc),
                K::Named(NamedKey::Enter) => self.input.keys.push(Key::Enter),
                K::Named(NamedKey::Backspace) => self.input.keys.push(Key::Back),
                _ => self.input.typed.extend(event.text.iter().flat_map(|t| t.chars()).filter(|c| !c.is_control())),
            },
            _ => {}
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.next {
            self.next = now + Duration::from_millis(16);
            if let Some(s) = &mut self.shown {
                self.w.frame(&mut self.canvas, &self.input);
                self.input = Input { mouse: self.input.mouse, down: self.input.down, ..Input::default() };
                s.show(&self.canvas);
            }
            if self.w.quit {
                el.exit();
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next));
    }
}

/// The system's window for choosing the disc image or the program on the disc.
#[cfg(not(windows))]
fn choose() -> Option<String> {
    let title = "Choose the Trickshot disc image or Trickshot.exe";
    let ways: [(&str, &[&str]); 2] = [("kdialog", &["--title", title, "--getopenfilename", "."]), ("zenity", &["--file-selection", "--title", title])];
    let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("KDE"));
    for (name, args) in if kde { [ways[0], ways[1]] } else { [ways[1], ways[0]] } {
        let home = std::env::var_os("HOME").unwrap_or(".".into());
        if let Ok(o) = std::process::Command::new(name).args(args).current_dir(home).stderr(std::process::Stdio::null()).output() {
            return String::from_utf8(o.stdout).ok().map(|s| s.trim_end_matches('\n').to_string()).filter(|s| !s.is_empty());
        }
    }
    None
}
#[cfg(windows)]
fn choose() -> Option<String> {
    use std::ffi::c_void;
    #[repr(C)]
    struct Ask {
        size: u32,
        owner: *const c_void,
        instance: *const c_void,
        filter: *const u16,
        custom: *const u16,
        custom_len: u32,
        index: u32,
        file: *mut u16,
        file_len: u32,
        name: *const u16,
        name_len: u32,
        dir: *const u16,
        title: *const u16,
        flags: u32,
        at: u32,
        ext: *const u16,
        data: isize,
        hook: *const c_void,
        template: *const u16,
        reserved: *const c_void,
        reserved2: u32,
        more: u32,
    }
    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(a: *mut Ask) -> i32;
    }
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let filter = wide("Trickshot disc (*.iso, Trickshot.exe)\0*.iso;Trickshot.exe\0All files\0*.*\0");
    let title = wide("Choose the Trickshot disc image or Trickshot.exe");
    let mut file = vec![0u16; 1024];
    // SAFETY: zero is a valid empty value for every field; the strings and the buffer outlive the call.
    unsafe {
        let mut a: Ask = std::mem::zeroed();
        a.size = std::mem::size_of::<Ask>() as u32;
        (a.filter, a.title, a.file, a.file_len) = (filter.as_ptr(), title.as_ptr(), file.as_mut_ptr(), 1024);
        // The file must exist, and the current folder stays as it is.
        a.flags = 0x1000 | 0x800 | 0x8;
        if GetOpenFileNameW(&mut a) == 0 {
            return None;
        }
    }
    let n = file.iter().position(|c| *c == 0)?;
    Some(String::from_utf16_lossy(&file[..n]))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |n: &str| args.iter().any(|a| a == n);
    let value = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    let fail = |e: String| -> ! {
        eprintln!("setup: {e}");
        std::process::exit(1)
    };
    // For makers: setup --pack OUT STUB GAME GAME_NAME, run in the project's folder.
    if let Some(out) = value("--pack") {
        let i = args.iter().position(|a| a == "--pack").unwrap();
        let [stub, game, name] = [2, 3, 4].map(|k| args.get(i + k).cloned().unwrap_or_default());
        let mut all = vec![(name, PathBuf::from(game)), ("icon.png".into(), "icon.png".into()), ("THIRD-PARTY.txt".into(), "THIRD-PARTY.txt".into())];
        // Only the wizard's own pictures: nothing of the original game goes into an installer.
        all.extend(LOOKS.map(|n| (format!("looks/{n}"), Path::new("looks").join(n))));
        return pack(Path::new(&stub), &all, Path::new(&out)).unwrap_or_else(|e| fail(e.to_string()));
    }
    let exe = std::env::current_exe().unwrap_or_else(|e| fail(e.to_string()));
    let payload = Payload::open(&exe).unwrap_or_else(|e| fail(e.to_string()));
    let beside = exe.parent().map(Path::to_path_buf).unwrap_or_default();
    let dir = value("--dir").map(|d| typed(&d)).unwrap_or_else(|| if payload.is_some() { usual() } else { beside.clone() });
    if has("--help") || has("-h") {
        return println!("Installs Trickshot, or removes it when started as \"uninstall\".\n\n--silent         no window, no questions\n--original PATH  the original game: disc image, Trickshot.exe or folder (searched for if left out)\n--edition NAME   minimal (original pictures) or remake (enlarged ones; downloads 47 MB); minimal if left out\n--dir FOLDER     another folder than {}\n--no-desktop     with --silent: no shortcut on the desktop\n--no-shortcuts   with --silent: none in the menu either", usual().display());
    }
    if has("--silent") {
        let on = !has("--no-shortcuts");
        let r = match &payload {
            Some(p) => {
                let disc = value("--original").map(|d| typed(&d)).or_else(disc::find).unwrap_or_else(|| fail("the original game was not found; show it with --original PATH".into()));
                let remake = match value("--edition").as_deref() {
                    None | Some("minimal") => false,
                    Some("remake") => true,
                    Some(e) => fail(format!("there is no edition {e}; choose minimal or remake")),
                };
                let last = Mutex::new(String::new());
                let plan = Plan { disc: std::path::absolute(&disc).unwrap_or(disc), remake, dir: dir.clone(), links: Links { menu: on, desktop: on && !has("--no-desktop") } };
                install(p, &plan, &|k, s| {
                    let mut l = last.lock().unwrap();
                    if remake && k < 0.95 && *l != s {
                        println!("{:3.0}% {s}", k * 100.0);
                        *l = s.into();
                    }
                    true
                })
            }
            None => remove(&dir, false, &|_, _| {}),
        };
        r.unwrap_or_else(|e| fail(e.to_string()));
        if payload.is_none() {
            vanish(&dir);
        }
        return println!("{} {}", if payload.is_some() { "Installed in" } else { "Removed from" }, dir.display());
    }
    // The wizard's own pictures, for as long as it runs.
    let looks = std::env::temp_dir().join(format!("trickshot-setup-{}", std::process::id()));
    std::fs::create_dir_all(&looks).unwrap_or_else(|e| fail(e.to_string()));
    for n in LOOKS {
        let data = match &payload {
            Some(p) => p.items.iter().find(|i| i.name == format!("looks/{n}")).and_then(|i| p.read(i).ok()),
            None => std::fs::read(beside.join("data").join(n)).ok(),
        };
        if let Some(d) = data {
            let _ = std::fs::write(looks.join(n), d);
        }
    }
    let el = EventLoop::new().unwrap_or_else(|e| fail(format!("no display: {e}\nIt also works without a window: setup --silent")));
    let mut m = Main { w: Wizard::new(payload, dir), canvas: Canvas::new(&looks), looks: looks.clone(), shown: None, input: Input::default(), next: Instant::now() };
    if m.w.payload.is_some() {
        m.w.search();
    }
    let r = el.run_app(&mut m);
    let gone = (m.w.page == Page::Gone).then(|| typed(&m.w.dir));
    drop(m);
    for n in LOOKS {
        let _ = std::fs::remove_file(looks.join(n));
    }
    let _ = std::fs::remove_dir(looks);
    if let Some(d) = gone {
        vanish(&d);
    }
    r.unwrap_or_else(|e| fail(e.to_string()));
}
