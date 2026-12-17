//! The game window (winit) and DOS keyboard/mouse state shared by every host. The translated game
//! owns its main loop, so window events are pumped from it instead of from a winit event loop.
use crate::Locked;
use crate::rg_log;
#[path = "controller.rs"]
mod controller;
#[path = "overlay.rs"]
pub mod overlay;
use controller::Controllers;
use overlay::Routed;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::{c_int, c_void};
use std::mem::ManuallyDrop;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
#[cfg(not(target_arch = "wasm32"))]
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
#[cfg(not(target_arch = "wasm32"))]
use winit::window::Fullscreen;
use winit::window::{CursorGrabMode, Window, WindowId};

mod capture;
mod keyboard;
mod mouse;
mod window;
use keyboard::dos_scan;
use mouse::picture;
#[derive(Default)]
struct Input {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    events: Option<EventLoop<()>>,
    window: Option<Arc<Window>>,
    state: InputState,
    controllers: Option<Controllers>,
    controllers_initialized: bool,
}
struct InputState {
    width: u32,
    height: u32,
    x: i32,
    y: i32,
    dx: i32,
    dy: i32,
    buttons: u32,
    cursor: bool,
    known: bool,
    focused: bool,
    /// The hidden pointer is held in the window.
    grabbed: bool,
    /// The player clicked into the window since it gained focus; until then the pointer stays free.
    engaged: bool,
    /// Held by a pointer lock: motion comes from raw device events, not positions.
    locked: bool,
    /// Sub-unit raw motion carried to the next event.
    remainder: (f64, f64),
    closed: bool,
    queue: VecDeque<u8>,
    held: [bool; 512],
    keyboard_held: [bool; 512],
    controller_held: [bool; 512],
}
impl Default for InputState {
    fn default() -> Self {
        Self {
            width: 640,
            height: 480,
            x: 0,
            y: 0,
            dx: 0,
            dy: 0,
            buttons: 0,
            cursor: true,
            known: false,
            focused: false,
            grabbed: false,
            engaged: false,
            locked: false,
            remainder: (0.0, 0.0),
            closed: false,
            queue: VecDeque::with_capacity(256),
            held: [false; 512],
            keyboard_held: [false; 512],
            controller_held: [false; 512],
        }
    }
}

// The window and the renderer's surface share process-lifetime state; their destructors must not
// run before the CRT's exit callbacks or under the Windows loader lock.
thread_local! { static INPUT: RefCell<ManuallyDrop<Input>> = RefCell::new(ManuallyDrop::new(Input::default())); }

/// Display choice from the command line: `--fullscreen` or `--window-size WIDTHxHEIGHT`.
/// The game keeps rendering at its own resolution; the renderer scales it to the window.
static DISPLAY: std::sync::Mutex<(bool, Option<(u32, u32)>)> = std::sync::Mutex::new((false, None));

pub fn set_display(fullscreen: bool, size: Option<(u32, u32)>) {
    let mut display = DISPLAY.locked();
    *display = (fullscreen || display.0, size.or(display.1));
}

pub fn parse_size(text: &str) -> Option<(u32, u32)> {
    let (w, h) = text.split_once(['x', 'X'])?;
    let (w, h): (u32, u32) = (w.parse().ok()?, h.parse().ok()?);
    ((320..=8192).contains(&w) && (240..=8192).contains(&h)).then_some((w, h))
}

/// The game cannot run without its window: say why and exit instead of letting the original
/// code treat the failed mouse reset or Glide open as an unsupported call.
fn window_failed(error: &str) -> ! {
    rg_log!(
        "Native window failed: {error}{}",
        window_hint(
            cfg!(target_os = "linux"),
            std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()),
            std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        )
    );
    rg_log!("FATAL Redguard could not open its game window and will exit.");
    crate::host::exit_cleanly(1)
}

fn window_hint(linux: bool, display: bool, wayland: bool) -> &'static str {
    match (linux, display || wayland) {
        (false, _) => "",
        (true, false) => {
            " (neither DISPLAY nor WAYLAND_DISPLAY is set: Maiko needs a desktop session)"
        }
        (true, true) => " (Maiko needs a Vulkan or OpenGL driver)",
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rg_input_window(width: u32, height: u32) -> *mut c_void {
    INPUT.with(|input| {
        input
            .borrow_mut()
            .window(width, height)
            .unwrap_or_else(|error| window_failed(&error))
    })
}

/// Let the player resize the game window (not in fullscreen).
pub fn set_resizable(resizable: bool) {
    INPUT.with(|input| {
        if let Some(window) = &input.borrow().window
            && !DISPLAY.locked().0
        {
            window.set_resizable(resizable);
            if resizable {
                window.set_min_inner_size(Some(winit::dpi::LogicalSize::new(320, 240)));
            }
        }
    })
}

/// For the host's C tests: feeds one window event through the paths real events take. `kind` 0
/// presses and 1 releases the DOS scan code `value`, 2 gains and 3 loses focus, 4 asks to close,
/// 5 moves the pointer to window pixel (`value & 0xffff`, `value >> 16`), 6 presses and 7
/// releases mouse buttons `value` (1 left, 2 right). Returns 0 for an unknown kind.
#[unsafe(no_mangle)]
pub extern "C" fn rg_input_test_event(kind: u32, value: u32) -> c_int {
    INPUT.with(|input| {
        let mut input = input.borrow_mut();
        match kind {
            0 | 1 => input.state.keyboard(value as u16 & 511, kind == 0, false),
            2 | 3 => input.focus(kind == 2),
            4 => input.state.closed = true,
            5 => input.cursor(f64::from(value & 0xffff), f64::from(value >> 16)),
            6 | 7 => input.mouse_button(value & 3, kind == 6),
            _ => return 0,
        }
        1
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn rg_input_pump() -> c_int {
    INPUT.with(|input| input.borrow_mut().pump()) as c_int
}

/// Paints the overlay over the presented frame, when it is open.
pub fn draw_overlay(target: overlay::Target<'_>) {
    INPUT.with(|input| {
        if let Some(window) = &input.borrow().window {
            let pixels = window.inner_size();
            let points = pixels.to_logical::<u32>(window.scale_factor());
            overlay::draw(
                target,
                (points.width, points.height),
                (pixels.width, pixels.height),
            );
        }
    })
}

/// The game window's raw handles and drawable size, for the renderer.
pub fn renderer_window() -> Option<(
    raw_window_handle::RawWindowHandle,
    raw_window_handle::RawDisplayHandle,
    (u32, u32),
)> {
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
    INPUT.with(|input| {
        let input = input.borrow();
        let window = input.window.as_ref()?;
        let handle = window.window_handle().ok()?.as_raw();
        let display = window.display_handle().ok()?.as_raw();
        let size = window.inner_size();
        Some((handle, display, (size.width, size.height)))
    })
}

/// The game window's drawable size in pixels.
pub fn drawable_size() -> Option<(u32, u32)> {
    INPUT.with(|input| {
        let size = input.borrow().window.as_ref()?.inner_size();
        Some((size.width, size.height))
    })
}

pub fn rg_input_take_scan() -> c_int {
    INPUT.with(|input| {
        input
            .borrow_mut()
            .state
            .queue
            .pop_front()
            .map_or(-1, c_int::from)
    })
}

/// The DOS mouse services (INT 33h) on the seven guest registers. All input/window calls
/// belong to the game thread that opened the window.
pub fn rg_mouse_service(regs: &mut [u32; 7]) -> c_int {
    INPUT.with(|input| {
        let mut input = input.borrow_mut();
        if !input.pump() {
            return 0;
        }
        match regs[0] & 65535 {
            0 => {
                if let Err(error) = input.window(640, 480) {
                    window_failed(&error);
                }
                input.state.buttons = 0;
                input.state.dx = 0;
                input.state.dy = 0;
                input.state.known = false;
                regs[0] = 65535;
                regs[1] = 2;
            }
            1 | 2 => {
                input.state.cursor = regs[0] & 65535 == 1;
                input.sync_cursor();
            }
            3 => {
                regs[1] = input.state.buttons;
                regs[2] = u32::from(input.state.x.wrapping_mul(2) as u16);
                regs[3] = u32::from(input.state.y as u16);
            }
            4 => {
                let Some(window) = input.window.clone() else {
                    return 0;
                };
                input.state.x = i32::from(regs[2] as u16) / 2;
                input.state.y = i32::from(regs[3] as u16);
                let size = window.inner_size();
                let (px, py, pw, ph) = picture(
                    (size.width, size.height),
                    (input.state.width, input.state.height),
                );
                // A locked pointer stays put; elsewhere the warp recenters it for mouselook.
                if input.state.focused
                    && input.state.engaged
                    && !input.state.locked
                    && !overlay::is_open()
                {
                    let _ = window.set_cursor_position(winit::dpi::PhysicalPosition::new(
                        (px + i64::from(input.state.x) * pw / i64::from(input.state.width.max(1)))
                            as i32,
                        (py + i64::from(input.state.y) * ph / i64::from(input.state.height.max(1)))
                            as i32,
                    ));
                }
                input.state.dx = 0;
                input.state.dy = 0;
                input.state.known = true;
            }
            0xb => {
                regs[2] = u32::from(input.state.dx as u16);
                regs[3] = u32::from(input.state.dy as u16);
                input.state.dx = 0;
                input.state.dy = 0;
            }
            _ => return 0,
        }
        1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_hint_names_the_missing_display() {
        assert_eq!(window_hint(false, false, true), "");
        assert!(window_hint(true, false, false).contains("DISPLAY"));
        assert!(window_hint(true, true, false).contains("OpenGL"));
        assert!(window_hint(true, false, true).contains("OpenGL"));
    }

    #[test]
    fn the_picture_keeps_its_aspect_centred_in_any_window() {
        assert_eq!(picture((640, 480), (640, 480)), (0, 0, 640, 480));
        assert_eq!(picture((1920, 1080), (640, 480)), (240, 0, 1440, 1080));
        assert_eq!(picture((800, 1000), (640, 480)), (0, 200, 800, 600));
    }

    #[test]
    fn window_size_accepts_only_sane_dimensions() {
        assert_eq!(parse_size("1600x1200"), Some((1600, 1200)));
        assert_eq!(parse_size("1280X720"), Some((1280, 720)));
        for bad in ["", "1600", "0x0", "100x100", "axb", "9000x9000", "1600x"] {
            assert_eq!(parse_size(bad), None, "{bad}");
        }
    }

    #[test]
    fn keypad_function_and_extended_keys_have_their_dos_codes() {
        use KeyCode::*;
        for (key, code) in [
            (Numpad0, 0x52),
            (Numpad1, 0x4f),
            (Numpad5, 0x4c),
            (Numpad9, 0x49),
            (NumpadDecimal, 0x53),
            (NumpadAdd, 0x4e),
            (NumpadSubtract, 0x4a),
            (NumpadMultiply, 0x37),
            (NumpadDivide, 0x135),
            (NumpadEnter, 0x11c),
            (F11, 0x57),
            (F12, 0x58),
            (IntlBackslash, 0x56),
            (ArrowUp, 0x148),
            (ControlRight, 0x11d),
            (KeyA, 0x1e),
            (KeyZ, 0x2c),
            (Digit0, 0xb),
        ] {
            assert_eq!(dos_scan(key), code, "{key:?}");
        }
        assert_eq!(dos_scan(KeyCode::MediaPlayPause), 0);
    }

    #[test]
    fn clicking_engages_play_without_attacking_and_focus_loss_releases_it() {
        let mut input = Input {
            state: InputState {
                focused: true,
                cursor: false,
                dx: 20,
                dy: 10,
                ..InputState::default()
            },
            ..Input::default()
        };
        assert!(!input.state.engaged);
        input.mouse_button(0, true);
        assert!(
            !input.state.engaged,
            "unsupported buttons do not take the pointer"
        );
        input.mouse_button(1, true);
        assert!(input.state.engaged);
        assert_eq!(
            (input.state.buttons, input.state.dx, input.state.dy),
            (0, 0, 0)
        );
        input.mouse_button(1, false);
        input.mouse_button(1, true);
        assert_eq!(input.state.buttons, 1, "subsequent clicks reach the game");
        input.focus(false);
        assert!(!input.state.engaged);
        assert_eq!(input.state.buttons, 0);
        input.focus(true);
        assert!(
            !input.state.engaged,
            "focus alone does not take the pointer again"
        );
        input.state.cursor = true;
        input.mouse_button(1, true);
        assert!(input.state.engaged);
        assert_eq!(
            input.state.buttons, 1,
            "the first menu click works normally"
        );
    }

    #[test]
    fn losing_focus_releases_held_keys_and_ignores_new_ones() {
        let mut input = Input {
            state: InputState {
                focused: true,
                ..InputState::default()
            },
            ..Input::default()
        };
        input.state.keyboard(0x148, true, false);
        assert_eq!(
            input.state.queue.drain(..).collect::<Vec<_>>(),
            [0xe0, 0x48]
        );
        input.focus(false);
        assert_eq!(
            input.state.queue.drain(..).collect::<Vec<_>>(),
            [0xe0, 0xc8]
        );
        input.state.keyboard(0x1e, true, false);
        assert!(input.state.queue.is_empty());
        input.mouse_button(1, true);
        assert_eq!(
            input.state.buttons, 0,
            "an unfocused window takes no clicks"
        );
    }

    #[test]
    fn locked_motion_scales_to_game_units_and_keeps_fractions() {
        let mut input = Input {
            state: InputState {
                focused: true,
                locked: true,
                x: 638,
                ..InputState::default()
            },
            ..Input::default()
        };
        input.state.motion((1280, 960), 3.0, -1.0);
        input.state.motion((1280, 960), 3.0, -1.0);
        assert_eq!((input.state.dx, input.state.dy), (3, -1));
        assert_eq!(
            (input.state.x, input.state.y),
            (639, 0),
            "positions stay on screen"
        );
        input.state.locked = false;
        input.state.motion((1280, 960), 10.0, 10.0);
        assert_eq!(input.state.dx, 3, "unlocked motion comes from positions");
    }

    #[test]
    fn full_key_queue_requests_close_without_exiting_or_partial_extended_scan() {
        let mut input = Input::default();
        for _ in 0..128 {
            input.state.scan(0x148, false);
        }
        assert_eq!(input.state.queue.len(), 256);
        input.state.scan(0x11d, false);
        assert!(input.state.closed);
        assert_eq!(input.state.queue.len(), 256);
        assert!(!input.state.held[0x11d]);
    }

    #[test]
    fn dos_key_queue_keeps_extended_releases_distinct() {
        let mut input = Input::default();
        for key in [
            KeyCode::ControlLeft,
            KeyCode::ControlRight,
            KeyCode::ArrowUp,
            KeyCode::Numpad8,
            KeyCode::Space,
        ] {
            let code = dos_scan(key);
            input.state.scan(code, false);
            input.state.scan(code, true);
            let mut expected = vec![(code & 127) as u8, (code & 127) as u8 | 128];
            if code & 256 != 0 {
                expected = vec![0xe0, expected[0], 0xe0, expected[1]];
            }
            assert_eq!(input.state.queue.drain(..).collect::<Vec<_>>(), expected);
            assert!(!input.state.held[usize::from(code)]);
        }
    }
}

#[cfg(test)]
#[path = "input_controller_tests.rs"]
mod controller_tests;
