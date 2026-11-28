//! The windowed preview: Ember at the window's size, stepped at 60 Hz on
//! the audio clock and shown through a surface. The pointer plays with the
//! gas and turns the camera as it does over a render target in rox.

use std::sync::Arc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

use roxr_ember::gpu::Gpu;

use crate::audio::{Clock, Track};
use crate::scene::{DT, Pointer, Scene, Setup};

/// The most steps one redraw catches up on.
const MAX_STEPS: u32 = 3;

pub fn run(track: Arc<Track>, clock: Clock, setup: Setup) -> Result<(), String> {
    let event_loop = EventLoop::new().map_err(|e| format!("no window system: {e}"))?;
    let mut app = App {
        track,
        clock,
        setup,
        state: None,
        error: None,
    };

    event_loop
        .run_app(&mut app)
        .map_err(|e| format!("window: {e}"))?;
    app.error.map_or(Ok(()), Err)
}

struct App {
    track: Arc<Track>,
    clock: Clock,
    setup: Setup,
    state: Option<State>,
    error: Option<String>,
}

struct State {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// The surface's format without the sRGB curve, which the blit draws to.
    view_format: wgpu::TextureFormat,
    gpu: Gpu,
    scene: Scene,
    present: Present,
    pointer: Pointer,
    /// Where a camera button went down, to tell a click from a drag.
    orbit_from: Option<[f32; 2]>,
    due: Instant,
    report: Instant,
    frames: u32,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }

        match State::new(event_loop, &self.track, self.setup) {
            Ok(state) => self.state = Some(state),
            Err(why) => {
                self.error = Some(why);
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(state) = &mut self.state else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::Resized(size) => state.resize(size.width, size.height),

            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                match event.logical_key {
                    Key::Named(NamedKey::Escape) => event_loop.exit(),
                    Key::Named(NamedKey::Space) => self.clock.toggle(),
                    Key::Character(c) if c.eq_ignore_ascii_case("r") => state.scene.reset(),
                    Key::Character(c) if c.eq_ignore_ascii_case("m") => {
                        let all = roxr_ember::mode::Mode::ALL;
                        let at = all
                            .iter()
                            .position(|&m| m == state.scene.mode())
                            .unwrap_or(0);
                        state.set_mode(all[(at + 1) % all.len()]);
                    }
                    // 1 to 9 pick the first nine modes and 0 the tenth.
                    Key::Character(c) => {
                        let picked = c
                            .parse::<usize>()
                            .ok()
                            .map(|n| if n == 0 { 10 } else { n })
                            .and_then(|n| roxr_ember::mode::Mode::ALL.get(n.wrapping_sub(1)));
                        if let Some(&mode) = picked {
                            state.set_mode(mode);
                        }
                    }
                    _ => {}
                }
            }

            WindowEvent::CursorMoved { position, .. } => {
                let size = state.window.inner_size();
                state.pointer.at = Some([
                    position.x as f32 / size.width.max(1) as f32,
                    position.y as f32 / size.height.max(1) as f32,
                ]);
            }

            WindowEvent::CursorLeft { .. } => {
                state.pointer = Pointer::default();
                state.orbit_from = None;
            }

            // The left button plays with the gas, the middle and the right
            // turn the camera, as under rox.
            WindowEvent::MouseInput {
                state: pressed,
                button,
                ..
            } => {
                let down = pressed == ElementState::Pressed;
                match button {
                    MouseButton::Left => {
                        state.pointer.stir = down;
                        state.pointer.poke |= down;
                    }
                    MouseButton::Middle | MouseButton::Right => {
                        state.pointer.orbit = down;
                        if down {
                            state.orbit_from = state.pointer.at;
                        } else if let (Some(from), Some(to)) =
                            (state.orbit_from.take(), state.pointer.at)
                        {
                            state.pointer.reset |= (to[0] - from[0]).hypot(to[1] - from[1]) < 0.01;
                        }
                    }
                    _ => {}
                }
            }

            WindowEvent::MouseWheel { delta, .. } => {
                state.pointer.scroll += match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 20.0,
                };
            }

            WindowEvent::RedrawRequested => {
                if let Err(why) = state.frame(&self.track, &self.clock) {
                    self.error = Some(why);
                    event_loop.exit();
                }
            }

            _ => {}
        }
    }

    // Steps on its own 60 Hz clock, as the renderer does in rox, whatever
    // the display's rate.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(state) = &self.state else {
            return;
        };

        if Instant::now() >= state.due {
            state.window.request_redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(state.due));
    }
}

impl State {
    fn new(event_loop: &ActiveEventLoop, track: &Track, setup: Setup) -> Result<State, String> {
        let attributes = Window::default_attributes()
            .with_title("Ember")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|e| format!("window: {e}"))?,
        );

        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(
                Box::new(event_loop.owned_display_handle()),
            ));
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| format!("surface: {e}"))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            ..Default::default()
        }))
        .map_err(|e| format!("no GPU adapter for the window: {e}"))?;
        let (gpu, name) = Gpu::from_adapter(&adapter)?;
        eprintln!("{name}");

        let caps = surface.get_capabilities(&adapter);
        let format = *caps.formats.first().ok_or("the surface offers no format")?;
        let view_format = format.remove_srgb_suffix();
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };

        let size = window.inner_size();
        let (width, height) = (size.width.max(16), size.height.max(16));
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            present_mode,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            color_space: wgpu::SurfaceColorSpace::Auto,
            view_formats: if view_format == format {
                vec![]
            } else {
                vec![view_format]
            },
        };
        surface.configure(&gpu.device, &config);

        let scene = Scene::new(&gpu, track, width, height, setup);
        let present = Present::new(&gpu, view_format, scene.render.image());

        Ok(State {
            window,
            surface,
            config,
            view_format,
            gpu,
            scene,
            present,
            pointer: Pointer::default(),
            orbit_from: None,
            due: Instant::now(),
            report: Instant::now(),
            frames: 0,
        })
    }

    /// Switches the running scene to `mode`, without a restart.
    fn set_mode(&mut self, mode: roxr_ember::mode::Mode) {
        eprintln!("mode {}", mode.name());
        self.scene.set_mode(mode);
    }

    fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (width.max(16), height.max(16));
        if (width, height) == (self.config.width, self.config.height) {
            return;
        }

        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.gpu.device, &self.config);
        self.scene.resize(width, height);
        self.present = Present::new(&self.gpu, self.view_format, self.scene.render.image());
    }

    fn frame(&mut self, track: &Track, clock: &Clock) -> Result<(), String> {
        let now = Instant::now();
        if now < self.due {
            return Ok(());
        }

        // A redraw waits for the compositor, which can let a step's slot
        // pass. The steps that are due all run, each at its own moment of
        // the music, and the last is drawn. Further behind than that, the
        // clock starts again from now.
        let step = Duration::from_secs_f32(DT);
        let due = (now - self.due).as_secs_f32() / DT;
        let steps = (due as u32 + 1).min(MAX_STEPS);
        let at = (!clock.paused()).then(|| clock.position());
        let mut drive = Default::default();
        for i in (0..steps).rev() {
            let at = at.map(|at| at - f64::from(i) * f64::from(DT));
            drive = self.scene.step(track, at, &self.pointer);
            // A click, a scroll and a reset are the step's that saw them.
            self.pointer.poke = false;
            self.pointer.scroll = 0.0;
            self.pointer.reset = false;
        }
        self.due = (self.due + step * steps).max(now - step);

        let texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture)
            | wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            // Lost or outdated with the window: configure again and skip
            // this frame.
            _ => {
                self.surface.configure(&self.gpu.device, &self.config);
                return Ok(());
            }
        };
        let view = texture.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.view_format),
            ..Default::default()
        });

        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.scene.record(&mut encoder, &drive);
        self.present.draw(&mut encoder, &view);
        self.gpu.queue.submit([encoder.finish()]);
        self.window.pre_present_notify();
        self.gpu.queue.present(texture);

        // A line every ten seconds, as the renderer logs in rox.
        self.frames += 1;
        if self.report.elapsed() >= Duration::from_secs(10) {
            let (sim, draw) = self.scene.timings();
            let ms = |t: Option<f64>| t.map_or("-".into(), |t| format!("{t:.2} ms"));
            let draw = draw.map(|(draw, _)| draw);
            eprintln!(
                "{:.1} s in: {} frames in {:.1} s, sim {}, draw {}, flares {:?}",
                clock.position() % track.seconds(),
                self.frames,
                self.report.elapsed().as_secs_f32(),
                ms(sim),
                ms(draw),
                self.scene.bursts()
            );
            self.frames = 0;
            self.report = Instant::now();
        }
        Ok(())
    }
}

/// A pass that draws the final image over the whole window.
struct Present {
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
}

impl Present {
    fn new(gpu: &Gpu, format: wgpu::TextureFormat, image: &wgpu::TextureView) -> Present {
        let module = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("present"),
                source: wgpu::ShaderSource::Wgsl(include_str!("present.wgsl").into()),
            });
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("present"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            });

        // The image is drawn at the window's size, so nearest is exact.
        let nearest = gpu.device.create_sampler(&Default::default());
        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("present"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(image),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&nearest),
                },
            ],
        });

        Present { pipeline, group }
    }

    fn draw(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("present"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.draw(0..3, 0..1);
    }
}
