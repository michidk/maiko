use super::*;
/// Collects window events and raw pointer motion while the loop is pumped.
#[derive(Default)]
struct Pending {
    events: Vec<WindowEvent>,
    motion: (f64, f64),
}

impl ApplicationHandler for Pending {
    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        self.events.push(event);
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event {
            self.motion.0 += delta.0;
            self.motion.1 += delta.1;
        }
    }
}

/// The browser runs winit's event loop from its own callbacks while the game waits for a frame;
/// they queue events here for the game's next pump.
#[cfg(target_arch = "wasm32")]
mod page {
    use super::*;
    use std::rc::Rc;
    thread_local! { pub(super) static QUEUE: Rc<RefCell<Pending>> = Rc::default(); }
    pub(super) struct Forward(pub(super) Rc<RefCell<Pending>>);
    impl ApplicationHandler for Forward {
        fn resumed(&mut self, _: &ActiveEventLoop) {}
        fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
            self.0.borrow_mut().window_event(event_loop, id, event);
        }
        fn device_event(&mut self, event_loop: &ActiveEventLoop, id: DeviceId, event: DeviceEvent) {
            self.0.borrow_mut().device_event(event_loop, id, event);
        }
    }
    /// The page's `<canvas id="maiko">`.
    pub(super) fn canvas() -> Option<web_sys::HtmlCanvasElement> {
        use wasm_bindgen::JsCast;
        web_sys::window()?
            .document()?
            .get_element_by_id("maiko")?
            .dyn_into()
            .ok()
    }
}

impl Input {
    pub(super) fn window(&mut self, width: u32, height: u32) -> Result<*mut c_void, String> {
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return Err("Invalid window dimensions".into());
        }
        self.state.width = width;
        self.state.height = height;
        if self.window.is_none() {
            let events = EventLoop::new().map_err(|e| e.to_string())?;
            #[cfg(not(target_arch = "wasm32"))]
            let attributes = {
                let (fullscreen, size) = *DISPLAY.locked();
                let (w, h) = size.unwrap_or((width, height));
                let attributes = Window::default_attributes()
                    .with_title(concat!(
                        "TESA: Redguard (Maiko v",
                        env!("CARGO_PKG_VERSION"),
                        ")"
                    ))
                    .with_inner_size(winit::dpi::LogicalSize::new(w, h));
                if fullscreen {
                    attributes.with_fullscreen(Some(Fullscreen::Borderless(None)))
                } else {
                    attributes
                }
            };
            // The page's canvas, sized by the page; winit follows it.
            #[cfg(target_arch = "wasm32")]
            let attributes = {
                use winit::platform::web::WindowAttributesExtWebSys;
                Window::default_attributes()
                    .with_canvas(Some(page::canvas().ok_or("the page has no game canvas")?))
                    .with_prevent_default(true)
                    .with_focusable(true)
            };
            // The game pumps its own loop, so the window is made outside a winit callback.
            #[allow(deprecated)]
            let window = events
                .create_window(attributes)
                .map_err(|e| e.to_string())?;
            self.window = Some(Arc::new(window));
            #[cfg(target_arch = "wasm32")]
            {
                use winit::platform::web::EventLoopExtWebSys;
                events.spawn_app(page::Forward(page::QUEUE.with(Clone::clone)));
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.events = Some(events);
            }
        } else if cfg!(not(target_arch = "wasm32"))
            && *DISPLAY.locked() == (false, None)
            && let Some(window) = &self.window
        {
            let _ = window.request_inner_size(winit::dpi::LogicalSize::new(width, height));
        }
        self.state.focused = true;
        let window = self.window.as_ref().ok_or("the window was not created")?;
        Ok(host_window_handle(window))
    }

    /// Shows the pointer for the game's menus and the overlay; otherwise hides it and holds it in
    /// the window: locked where the platform can (Wayland, macOS), else confined (Windows, X11).
    pub(super) fn sync_cursor(&mut self) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let (visible, hold) = self.state.capture(overlay::is_open());
        window.set_cursor_visible(visible);
        if hold == self.state.grabbed {
            return;
        }
        self.state.grabbed = hold;
        self.state.locked = false;
        self.state.known = false;
        if !hold {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
        } else if window.set_cursor_grab(CursorGrabMode::Locked).is_ok() {
            self.state.locked = true;
            self.state.remainder = (0.0, 0.0);
        } else if let Err(error) = window.set_cursor_grab(CursorGrabMode::Confined) {
            rg_log!("Pointer grab unavailable: {error}");
        }
    }

    fn overlay_toggled(&mut self, open: bool) {
        if open {
            self.state.release_game_input();
        } else {
            self.controller_keys();
        }
        self.sync_cursor();
    }

    fn controller_keys(&mut self) {
        let keys = if self.state.focused && !overlay::is_open() {
            self.controllers
                .as_ref()
                .map_or([false; 512], Controllers::keys)
        } else {
            [false; 512]
        };
        self.state.apply_controller(keys);
    }

    pub(super) fn focus(&mut self, focused: bool) {
        self.state.focused = focused;
        if focused {
            self.state.known = false;
            if let Some(controllers) = &mut self.controllers {
                controllers.refresh();
            }
            self.controller_keys();
        } else {
            self.state.engaged = false;
            self.state.release_game_input();
        }
        self.sync_cursor();
    }

    pub(super) fn cursor(&mut self, x: f64, y: f64) {
        if let Some(window) = &self.window {
            let size = window.inner_size();
            self.state.cursor(x, y, (size.width, size.height));
        }
    }
    pub(super) fn mouse_button(&mut self, mask: u32, pressed: bool) {
        if pressed && mask != 0 && self.state.focused && !self.state.engaged {
            self.state.engaged = true;
            self.state.dx = 0;
            self.state.dy = 0;
            self.state.known = false;
            self.sync_cursor();
            // In play, the click that takes the pointer is not also an attack.
            if !self.state.cursor && !overlay::is_open() {
                return;
            }
        }
        if !pressed {
            self.state.buttons &= !mask;
        } else if self.state.focused {
            self.state.buttons |= mask;
        }
    }

    pub(super) fn pump(&mut self) -> bool {
        // After a close the window may already be destroyed, and winit panics when asked for
        // its size (issue #61). The caller exits cleanly on the next service call.
        if self.state.closed {
            return false;
        }
        if !self.controllers_initialized && self.window.is_some() {
            // Controller failure must not prevent keyboard-only play or retry each frame.
            self.controllers_initialized = true;
            match Controllers::new() {
                Ok(controllers) => self.controllers = Some(controllers),
                Err(error) => rg_log!("Native controllers unavailable: {error}"),
            }
            self.controller_keys();
        }
        if self.controllers.as_mut().is_some_and(Controllers::poll) {
            self.controller_keys();
        }
        #[cfg(not(target_arch = "wasm32"))]
        let mut pending = Pending::default();
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(events) = &mut self.events
            && let PumpStatus::Exit(_) = events.pump_app_events(Some(Duration::ZERO), &mut pending)
        {
            self.state.closed = true;
        }
        #[cfg(target_arch = "wasm32")]
        let pending = page::QUEUE.with(|queue| std::mem::take(&mut *queue.borrow_mut()));
        if let Some(event) = pending
            .events
            .iter()
            .find(|event| matches!(event, WindowEvent::CloseRequested | WindowEvent::Destroyed))
        {
            rg_log!("event=input-exit-request source={event:?}");
            self.state.closed = true;
        }
        if self.state.closed {
            return false;
        }
        let scale = self.window.as_ref().map_or(1.0, |w| w.scale_factor());
        if let Some(size) = self.window.as_ref().map(|w| w.inner_size())
            && !overlay::is_open()
        {
            self.state.motion(
                (size.width, size.height),
                pending.motion.0,
                pending.motion.1,
            );
        }
        for event in pending.events {
            match overlay::route(&event, scale) {
                Routed::Game => {}
                Routed::Consumed => continue,
                Routed::Toggled(open) => {
                    self.overlay_toggled(open);
                    continue;
                }
            }
            match event {
                WindowEvent::Focused(focused) => self.focus(focused),
                WindowEvent::KeyboardInput {
                    event,
                    is_synthetic,
                    ..
                } => {
                    let PhysicalKey::Code(key) = event.physical_key else {
                        continue;
                    };
                    let down = event.state == ElementState::Pressed;
                    // Keys still held when focus returns (Alt+Tab) are not new presses: a
                    // synthetic Tab would toggle walk mode.
                    if is_synthetic && down {
                        continue;
                    }
                    if matches!(key, KeyCode::Escape | KeyCode::F10) && down && !event.repeat {
                        rg_log!(
                            "event=input-navigation key={key:?} focused={} overlay={}",
                            self.state.focused,
                            overlay::is_open()
                        );
                    }
                    self.state.keyboard(dos_scan(key), down, event.repeat);
                }
                WindowEvent::CursorMoved { position, .. } => self.cursor(position.x, position.y),
                WindowEvent::MouseInput { state, button, .. } => {
                    let mask = match button {
                        MouseButton::Left => 1,
                        MouseButton::Right => 2,
                        _ => 0,
                    };
                    self.mouse_button(mask, state == ElementState::Pressed);
                }
                _ => {}
            }
        }
        !self.state.closed
    }
}

/// The handle `rg_input_window` gives the C host: the HWND on Windows, where the host's tests post
/// messages to it, and an opaque non-null pointer elsewhere.
fn host_window_handle(window: &Arc<Window>) -> *mut c_void {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get() as *mut c_void,
        _ => Arc::as_ptr(window).cast_mut().cast(),
    }
}
