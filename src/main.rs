//! The window: feeds input to the game at 60 Hz and shows each finished picture.
// No console window beside the game.
#![cfg_attr(windows, windows_subsystem = "windows")]
use std::path::PathBuf;
use std::time::{Duration, Instant};
use trickshot::{app::App, audio::Audio, club::Store, gfx::*, ui, window::Shown};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalPosition;
use winit::event::*;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorGrabMode, Fullscreen, WindowId};

const TICK: Duration = Duration::from_nanos(16_666_667);

struct Main {
    data: PathBuf,
    /// Asked for on the command line; wins over the player's setting.
    windowed: bool,
    driver: Option<u8>,
    /// The setting the running graphics were opened with.
    opened: u8,
    full: bool,
    picture: bool,
    count: (u32, Instant),
    canvas: Canvas,
    app: App,
    audio: Audio,
    shown: Option<Shown>,
    input: ui::Input,
    mods: ModifiersState,
    grabbed: bool,
    next: Instant,
    failed: Option<String>,
}

impl Main {
    fn open(&mut self, el: &ActiveEventLoop) -> Result<Shown, String> {
        self.full = !self.windowed && !self.app.store.me().options.window;
        self.opened = self.app.store.me().options.renderer;
        let gl = self.driver.unwrap_or(self.opened) == 2;
        let s = Shown::open(el, &self.data, "Trickshot", [1280, 720], self.full, gl)?;
        s.window.set_cursor_visible(false);
        self.app.driver = s.gpu.name();
        Ok(s)
    }

    fn grab(&mut self, on: bool) {
        let Some(s) = &self.shown else { return };
        if on == self.grabbed {
            return;
        }
        if on {
            // Wayland can lock the pointer; X11 can only confine it. Either keeps the strokes coming.
            let _ = s.window.set_cursor_grab(CursorGrabMode::Locked).or_else(|_| s.window.set_cursor_grab(CursorGrabMode::Confined));
        } else {
            let _ = s.window.set_cursor_grab(CursorGrabMode::None);
        }
        self.grabbed = on;
    }

    fn step(&mut self, el: &ActiveEventLoop) {
        // A driver picked in the menu takes over at once, in a new window.
        let o = self.app.store.me().options.clone();
        if self.shown.is_some() && self.driver.is_none() && o.renderer != self.opened {
            self.grab(false);
            self.shown = None;
            match self.open(el) {
                Ok(s) => self.shown = Some(s),
                Err(e) => {
                    self.failed = Some(e);
                    return el.exit();
                }
            }
        }
        if let Some(s) = &mut self.shown {
            if o.window == self.full && !self.windowed {
                self.full = !o.window;
                s.window.set_fullscreen(self.full.then_some(Fullscreen::Borderless(None)));
            }
            if o.vsync != s.vsync {
                s.vsync = o.vsync;
                s.config.present_mode = if o.vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync };
                s.surface.configure(&s.gpu.device, &s.config);
            }
            s.gpu.finish = o.finish();
        }
        self.count.0 += 1;
        if self.count.1.elapsed() >= Duration::from_secs(1) {
            self.app.fps = (self.count.0 as f32 / self.count.1.elapsed().as_secs_f32()).round() as u32;
            self.count = (0, Instant::now());
        }
        self.app.frame(&mut self.canvas, &self.input, &mut self.audio);
        let i = &mut self.input;
        (i.delta, i.hit, i.up, i.wheel) = ([0.0; 2], [false; 2], [false; 2], 0.0);
        i.keys.clear();
        i.typed.clear();
        self.grab(self.app.captures_mouse());
        if self.app.quit {
            el.exit();
            return;
        }
        let Some(s) = &mut self.shown else { return };
        s.gpu.render(&self.canvas);
        if std::mem::take(&mut self.picture) {
            let dir = pictures().unwrap_or_else(|| self.app.store.folder().join("screenshots"));
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let to = dir.join(format!("trickshot-{t}.png"));
            let done = std::fs::create_dir_all(&dir).and_then(|_| s.gpu.try_save(&to));
            self.app.say(match done {
                Ok(()) => format!("Picture saved: {}", to.display()),
                Err(e) => format!("The picture could not be saved: {e}"),
            });
        }
        match s.surface.get_current_texture() {
            Ok(f) => s.gpu.present(f, s.config.format),
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => s.surface.configure(&s.gpu.device, &s.config),
            Err(wgpu::SurfaceError::Timeout) => {}
            Err(e) => {
                self.failed = Some(e.to_string());
                el.exit();
            }
        }
    }
}

impl ApplicationHandler for Main {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.shown.is_none() {
            match self.open(el) {
                Ok(s) => self.shown = Some(s),
                Err(e) => {
                    self.failed = Some(e);
                    el.exit();
                }
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        match e {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                if let Some(s) = &mut self.shown {
                    (s.config.width, s.config.height) = (size.width, size.height);
                    s.surface.configure(&s.gpu.device, &s.config);
                    s.gpu.resize([size.width, size.height]);
                }
            }
            WindowEvent::CursorMoved { position: PhysicalPosition { x, y }, .. } if !self.grabbed => {
                if let Some(s) = &self.shown {
                    let [ox, oy, kx, ky] = self.canvas.fit([s.config.width, s.config.height]);
                    let p = [((x as f32 - ox) / kx).clamp(0.0, self.canvas.w), ((y as f32 - oy) / ky).clamp(0.0, H)];
                    let i = &mut self.input;
                    i.delta = [i.delta[0] + p[0] - i.mouse[0], i.delta[1] + p[1] - i.mouse[1]];
                    i.mouse = p;
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    MouseButton::Left => 0,
                    MouseButton::Right => 1,
                    _ => return,
                };
                let on = state == ElementState::Pressed;
                self.input.down[b] = on;
                if on {
                    self.input.hit[b] = true;
                } else {
                    self.input.up[b] = true;
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.input.wheel += match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                }
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::Focused(on) => {
                if !on {
                    self.input.down = [false; 2];
                }
                self.audio.hush(!on && self.app.store.me().options.hush);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                use ui::Key as K;
                let full = event.logical_key == Key::Named(NamedKey::F11) || event.logical_key == Key::Named(NamedKey::Enter) && self.mods.alt_key();
                if full && !event.repeat {
                    self.windowed = false;
                    self.app.store.me().options.window = self.full;
                    return;
                }
                if event.logical_key == Key::Named(NamedKey::F12) {
                    self.picture |= !event.repeat;
                    return;
                }
                let k = match &event.logical_key {
                    Key::Named(n) => match n {
                        NamedKey::Escape => K::Esc,
                        NamedKey::Enter => K::Enter,
                        NamedKey::Backspace => K::Back,
                        NamedKey::ArrowUp => K::Up,
                        NamedKey::ArrowDown => K::Down,
                        NamedKey::ArrowLeft => K::Left,
                        NamedKey::ArrowRight => K::Right,
                        NamedKey::PageUp => K::PageUp,
                        NamedKey::PageDown => K::PageDown,
                        NamedKey::F1 => K::F(1),
                        NamedKey::F2 => K::F(2),
                        NamedKey::F3 => K::F(3),
                        NamedKey::F4 => K::F(4),
                        NamedKey::F5 => K::F(5),
                        NamedKey::F6 => K::F(6),
                        NamedKey::Space => {
                            self.input.typed.push(' ');
                            return;
                        }
                        _ => return,
                    },
                    _ => {
                        if let Some(t) = event.text.as_ref().filter(|_| !self.mods.control_key()) {
                            self.input.typed.push_str(t);
                        }
                        return;
                    }
                };
                self.input.keys.push(k);
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, e: DeviceEvent) {
        if let (DeviceEvent::MouseMotion { delta }, true) = (e, self.grabbed) {
            self.input.delta[0] += delta.0 as f32;
            self.input.delta[1] += delta.1 as f32;
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.next {
            // After a stall, carry on from now rather than race to catch up.
            self.next = (self.next + TICK).max(now - TICK);
            self.step(el);
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next));
    }
}

/// Looks beside the program, then where cargo runs it, then in the user's data folder.
fn find_data(home: &std::path::Path) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok();
    let beside = exe.iter().flat_map(|e| e.ancestors().skip(1).take(3)).map(|d| d.join("data"));
    beside.chain([PathBuf::from("data"), home.join("data")]).find(|d| d.join("font.txt").exists())
}

/// The desktop's own pictures folder.
fn pictures() -> Option<PathBuf> {
    let dir = if cfg!(windows) {
        PathBuf::from(std::env::var_os("USERPROFILE")?).join("Pictures")
    } else {
        let o = std::process::Command::new("xdg-user-dir").arg("PICTURES").output().ok()?;
        PathBuf::from(String::from_utf8(o.stdout).ok()?.trim())
    };
    (dir.is_absolute() && dir.is_dir()).then(|| dir.join("Trickshot"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("trickshot [--window] [--mute] [--opengl | --vulkan]\n\nF11 or Alt+Enter switches full screen, F12 saves a picture.\nSaves: $XDG_DATA_HOME/trickshot (~/.local/share/trickshot), on Windows %APPDATA%\\Trickshot.");
        return;
    }
    let var = |n: &str| std::env::var_os(n).filter(|d| !d.is_empty()).map(PathBuf::from);
    let home = if cfg!(windows) {
        var("APPDATA").unwrap_or_else(|| ".".into()).join("Trickshot")
    } else {
        var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share"))).unwrap_or_else(|| ".".into()).join("trickshot")
    };
    let Some(data) = find_data(&home) else {
        eprintln!("trickshot: the 'data' folder is missing; it belongs next to the program");
        std::process::exit(1);
    };
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos() ^ d.as_secs() as u32);
    let el = match EventLoop::new() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("trickshot: no display: {e}");
            std::process::exit(1);
        }
    };
    let mut app = App::new(&data, Store::open(&home), seed);
    app.net = Some(trickshot::net::Config::new(Some(home.join("nodes.txt"))));
    let mute = args.iter().any(|a| a == "--mute");
    let mut m = Main {
        windowed: args.iter().any(|a| a == "--window"),
        canvas: Canvas::new(&data),
        driver: args.iter().find_map(|a| match &a[..] {
            "--vulkan" => Some(1),
            "--opengl" => Some(2),
            _ => None,
        }),
        opened: 0,
        full: true,
        picture: false,
        count: (0, Instant::now()),
        app,
        audio: if mute { Audio::silent() } else { Audio::open(&data) },
        data,
        shown: None,
        input: ui::Input::default(),
        mods: ModifiersState::default(),
        grabbed: false,
        next: Instant::now(),
        failed: None,
    };
    let end = el.run_app(&mut m);
    m.app.save();
    if let Some(e) = m.failed.or(end.err().map(|e| e.to_string())) {
        eprintln!("trickshot: {e}");
        std::process::exit(1);
    }
}
