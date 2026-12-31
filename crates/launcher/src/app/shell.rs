use super::{App, HEIGHT, WIDTH, gpu::Gpu, theme::theme};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};
/// The launcher window around [`App`]: winit events in, egui frames out. While the game runs
/// the window is hidden and the loop only checks on the game twice a second.
struct Shell {
    app: App,
    context: egui::Context,
    window: Option<Arc<Window>>,
    state: Option<egui_winit::State>,
    gpu: Option<Gpu>,
    hidden: bool,
    repaint_at: Option<Instant>,
    error: Option<String>,
}

impl Shell {
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<(), String> {
        let mut attributes = Window::default_attributes()
            .with_title(concat!("Maiko Launcher (v", env!("CARGO_PKG_VERSION"), ")"))
            .with_inner_size(winit::dpi::LogicalSize::new(WIDTH, HEIGHT))
            .with_min_inner_size(winit::dpi::LogicalSize::new(WIDTH, HEIGHT))
            .with_max_inner_size(winit::dpi::LogicalSize::new(WIDTH, HEIGHT))
            .with_resizable(false);
        if let Some(monitor) = event_loop.primary_monitor() {
            let (screen, scale) = (monitor.size(), monitor.scale_factor());
            let x = (f64::from(screen.width) - f64::from(WIDTH) * scale) / 2.0;
            let y = (f64::from(screen.height) - f64::from(HEIGHT) * scale) / 2.0;
            attributes =
                attributes.with_position(winit::dpi::PhysicalPosition::new(x.max(0.0), y.max(0.0)));
        }
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|e| e.to_string())?,
        );
        self.gpu = Some(Gpu::new(window.clone())?);
        self.state = Some(egui_winit::State::new(
            self.context.clone(),
            egui::ViewportId::ROOT,
            event_loop,
            Some(window.scale_factor() as f32),
            None,
            None,
        ));
        self.window = Some(window);
        Ok(())
    }

    fn frame(&mut self) {
        let (Some(window), Some(state), Some(gpu)) = (&self.window, &mut self.state, &mut self.gpu)
        else {
            return;
        };
        // The 640x480 screen is zoomed to fit the window; App::ui centres it with black bars.
        let size = window.inner_size();
        let native = window.scale_factor() as f32;
        let zoom = (size.width as f32 / (WIDTH as f32 * native))
            .min(size.height as f32 / (HEIGHT as f32 * native));
        if zoom > 0.0 && (self.context.zoom_factor() - zoom).abs() > 0.001 {
            self.context.set_zoom_factor(zoom);
        }
        let input = state.take_egui_input(window);
        for event in &input.events {
            if let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            {
                self.app.key(*key, modifiers.shift);
            }
        }
        let mut output = self.context.run_ui(input, |ui| self.app.ui(ui));
        state.handle_platform_output(window, output.platform_output);
        let primitives = self
            .context
            .tessellate(output.shapes, output.pixels_per_point);
        gpu.paint(
            &primitives,
            &mut output.textures_delta,
            output.pixels_per_point,
        );
        let delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::MAX, |viewport| viewport.repaint_delay);
        self.repaint_at = Instant::now().checked_add(delay);
    }
}

impl ApplicationHandler for Shell {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none()
            && let Err(error) = self.open(event_loop)
        {
            self.error = Some(error);
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let (Some(window), Some(state)) = (&self.window, &mut self.state) else {
            return;
        };
        let response = state.on_window_event(window, &event);
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.resize(size.width, size.height);
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => self.frame(),
            _ if response.repaint => window.request_redraw(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.app.watch_game();
        if self.app.quit {
            event_loop.exit();
            return;
        }
        let Some(window) = &self.window else { return };
        if self.app.game_process.is_some() != self.hidden {
            self.hidden = !self.hidden;
            window.set_visible(!self.hidden);
            if !self.hidden {
                window.focus_window();
                window.request_redraw();
            }
        }
        if self.hidden {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                Instant::now() + Duration::from_millis(500),
            ));
            return;
        }
        match self.repaint_at {
            Some(at) if at <= Instant::now() => {
                self.repaint_at = None;
                window.request_redraw();
            }
            Some(at) => event_loop.set_control_flow(ControlFlow::WaitUntil(at)),
            None => event_loop.set_control_flow(ControlFlow::Wait),
        }
    }
}

pub(super) fn run() -> Result<(), String> {
    let program = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .parent()
        .ok_or("the launcher has no folder")?
        .to_path_buf();
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    let context = egui::Context::default();
    theme(&context);
    let mut shell = Shell {
        app: App::new(program),
        context,
        window: None,
        state: None,
        gpu: None,
        hidden: false,
        repaint_at: None,
        error: None,
    };
    event_loop.run_app(&mut shell).map_err(|e| e.to_string())?;
    shell.error.map_or(Ok(()), Err)
}
