//! An egui UI drawn into a winit window with wgpu: the setup shared by
//! pippin's own windows (not the viewer, which composites egui over video
//! in `render.rs`).

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::window::Window;

pub struct EguiSurface {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    view_format: wgpu::TextureFormat,
    renderer: egui_wgpu::Renderer,
    state: egui_winit::State,
    ctx: egui::Context,
    clear: wgpu::Color,
}

impl EguiSurface {
    pub fn new(instance: &wgpu::Instance, window: Arc<Window>, ctx: egui::Context, clear: egui::Color32) -> Result<Self> {
        let size = window.inner_size();
        let surface = instance.create_surface(window.clone()).context("creating surface")?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .context("no GPU adapter for the window")?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("pippin ui"),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .context("creating GPU device")?;
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| {
                matches!(f.remove_srgb_suffix(), wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm)
            })
            .or_else(|| caps.formats.first().copied())
            .context("the surface supports no formats")?;
        // egui blends in gamma space and wants a non-sRGB target.
        let view_format = format.remove_srgb_suffix();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: *caps.alpha_modes.first().context("the surface supports no alpha modes")?,
            color_space: wgpu::SurfaceColorSpace::Auto,
            view_formats: if view_format != format { vec![view_format] } else { vec![] },
        };
        surface.configure(&device, &config);
        let renderer = egui_wgpu::Renderer::new(&device, view_format, Default::default());
        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(device.limits().max_texture_dimension_2d as usize),
        );
        let [r, g, b, _] = clear.to_array();
        let clear = wgpu::Color { r: r as f64 / 255.0, g: g as f64 / 255.0, b: b as f64 / 255.0, a: 1.0 };
        Ok(Self { window, surface, device, queue, config, view_format, renderer, state, ctx, clear })
    }

    /// Passes a window event to egui; returns whether it wants a repaint.
    pub fn on_window_event(&mut self, event: &WindowEvent) -> bool {
        if matches!(event, WindowEvent::RedrawRequested) {
            return false;
        }
        self.state.on_window_event(&self.window, event).repaint
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width > 0 && size.height > 0 {
            self.config.width = size.width;
            self.config.height = size.height;
            self.surface.configure(&self.device, &self.config);
            self.window.request_redraw();
        }
    }

    /// Runs and draws one frame. Returns how soon egui wants the next one.
    pub fn frame(&mut self, run: impl FnMut(&mut egui::Ui)) -> Option<Duration> {
        let raw = self.state.take_egui_input(&self.window);
        let mut out = self.ctx.run_ui(raw, run);
        self.state.handle_platform_output(&self.window, std::mem::take(&mut out.platform_output));
        let delay = out.viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.repaint_delay);
        let jobs = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        for (id, deltas) in &out.textures_delta.set {
            for delta in deltas {
                self.renderer.update_texture(&self.device, &self.queue, *id, delta);
            }
        }
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: out.pixels_per_point,
        };
        match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor { format: Some(self.view_format), ..Default::default() });
                let mut enc = self.device.create_command_encoder(&Default::default());
                let extra = self.renderer.update_buffers(&self.device, &self.queue, &mut enc, &jobs, &screen);
                {
                    let mut pass = enc
                        .begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("pippin ui"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: &view,
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(self.clear),
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            ..Default::default()
                        })
                        .forget_lifetime();
                    self.renderer.render(&mut pass, &jobs, &screen);
                }
                self.queue.submit(extra.into_iter().chain([enc.finish()]));
                self.queue.present(frame);
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                self.window.request_redraw();
            }
            _ => {}
        }
        for id in &out.textures_delta.free {
            self.renderer.free_texture(id);
        }
        delay
    }
}
