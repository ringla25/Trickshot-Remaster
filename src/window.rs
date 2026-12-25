//! A window with a graphics card behind it, for the game and for its installer.
use crate::gfx::{Canvas, Gpu};
use std::path::Path;
use std::sync::Arc;
use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Fullscreen, Icon, Window};

pub struct Shown {
    pub window: Arc<Window>,
    pub surface: wgpu::Surface<'static>,
    pub config: wgpu::SurfaceConfiguration,
    pub gpu: Gpu,
    pub vsync: bool,
}

impl Shown {
    /// Vulkan first, or OpenGL first with `gl`; but any that works is better than none.
    pub fn open(el: &ActiveEventLoop, data: &Path, title: &str, size: [u32; 2], full: bool, gl: bool) -> Result<Shown, String> {
        let icon = Icon::from_rgba(include_bytes!("assets/icon.rgba").to_vec(), 64, 64).ok();
        let mut at = Window::default_attributes().with_title(title).with_window_icon(icon).with_inner_size(LogicalSize::new(size[0], size[1]));
        #[cfg(target_os = "linux")]
        {
            use winit::platform::wayland::WindowAttributesExtWayland;
            at = at.with_name("trickshot", "trickshot");
        }
        if full {
            at = at.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = Arc::new(el.create_window(at).map_err(|e| e.to_string())?);
        let size = window.inner_size();
        let size = [size.width.max(1), size.height.max(1)];
        let mut order = [wgpu::Backends::VULKAN, wgpu::Backends::GL];
        if gl {
            order.reverse();
        }
        let mut why = Vec::new();
        let mut got = None;
        for b in order {
            let instance = Gpu::instance(b);
            let one = instance.create_surface(window.clone()).map_err(|e| e.to_string()).and_then(|s| Ok((Gpu::new(&instance, Some(&s), data, size)?, s)));
            match one {
                Ok(g) => {
                    got = Some(g);
                    break;
                }
                Err(e) => why.push(e),
            }
        }
        let (gpu, surface) = got.ok_or_else(|| format!("neither Vulkan nor OpenGL works here: {}", why.join("; ")))?;
        let caps = surface.get_capabilities(&gpu.adapter);
        // The picture is already in display space, so take a format that does not convert again.
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).or(caps.formats.first().copied()).ok_or("this GPU cannot show the window")?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size[0],
            height: size[1],
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: Vec::new(),
        };
        surface.configure(&gpu.device, &config);
        Ok(Shown { window, surface, config, gpu, vsync: true })
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        if w > 0 && h > 0 {
            (self.config.width, self.config.height) = (w, h);
            self.surface.configure(&self.gpu.device, &self.config);
            self.gpu.resize([w, h]);
        }
    }

    pub fn show(&mut self, c: &Canvas) {
        self.gpu.render(c);
        match self.surface.get_current_texture() {
            Ok(f) => self.gpu.present(f, self.config.format),
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => self.surface.configure(&self.gpu.device, &self.config),
            Err(_) => {}
        }
    }
}
