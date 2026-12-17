use super::{InputState, KeyCode, rg_log};
/// The DOS (set 1) scan code of a physical key; extended keys carry bit 8. 0 for keys DOS lacks.
pub(super) fn dos_scan(key: KeyCode) -> u16 {
    use KeyCode::*;
    match key {
        KeyA => 0x1e,
        KeyB => 0x30,
        KeyC => 0x2e,
        KeyD => 0x20,
        KeyE => 0x12,
        KeyF => 0x21,
        KeyG => 0x22,
        KeyH => 0x23,
        KeyI => 0x17,
        KeyJ => 0x24,
        KeyK => 0x25,
        KeyL => 0x26,
        KeyM => 0x32,
        KeyN => 0x31,
        KeyO => 0x18,
        KeyP => 0x19,
        KeyQ => 0x10,
        KeyR => 0x13,
        KeyS => 0x1f,
        KeyT => 0x14,
        KeyU => 0x16,
        KeyV => 0x2f,
        KeyW => 0x11,
        KeyX => 0x2d,
        KeyY => 0x15,
        KeyZ => 0x2c,
        Digit1 => 2,
        Digit2 => 3,
        Digit3 => 4,
        Digit4 => 5,
        Digit5 => 6,
        Digit6 => 7,
        Digit7 => 8,
        Digit8 => 9,
        Digit9 => 0xa,
        Digit0 => 0xb,
        F1 => 0x3b,
        F2 => 0x3c,
        F3 => 0x3d,
        F4 => 0x3e,
        F5 => 0x3f,
        F6 => 0x40,
        F7 => 0x41,
        F8 => 0x42,
        F9 => 0x43,
        F10 => 0x44,
        F11 => 0x57,
        F12 => 0x58,
        Enter => 0x1c,
        Escape => 1,
        Space => 0x39,
        Tab => 0xf,
        Backspace => 0xe,
        Minus => 0xc,
        Equal => 0xd,
        BracketLeft => 0x1a,
        BracketRight => 0x1b,
        Semicolon => 0x27,
        Quote => 0x28,
        Backquote => 0x29,
        Backslash => 0x2b,
        Comma => 0x33,
        Period => 0x34,
        Slash => 0x35,
        ShiftLeft => 0x2a,
        ShiftRight => 0x36,
        ControlLeft => 0x1d,
        ControlRight => 0x11d,
        AltLeft => 0x38,
        AltRight => 0x138,
        CapsLock => 0x3a,
        NumLock => 0x45,
        ScrollLock => 0x46,
        ArrowUp => 0x148,
        ArrowDown => 0x150,
        ArrowLeft => 0x14b,
        ArrowRight => 0x14d,
        Home => 0x147,
        End => 0x14f,
        PageUp => 0x149,
        PageDown => 0x151,
        Insert => 0x152,
        Delete => 0x153,
        Numpad0 => 0x52,
        Numpad1 => 0x4f,
        Numpad2 => 0x50,
        Numpad3 => 0x51,
        Numpad4 => 0x4b,
        Numpad5 => 0x4c,
        Numpad6 => 0x4d,
        Numpad7 => 0x47,
        Numpad8 => 0x48,
        Numpad9 => 0x49,
        NumpadDecimal => 0x53,
        NumpadAdd => 0x4e,
        NumpadSubtract => 0x4a,
        NumpadMultiply => 0x37,
        NumpadDivide => 0x135,
        NumpadEnter => 0x11c,
        IntlBackslash => 0x56,
        _ => 0,
    }
}

impl InputState {
    pub(super) fn scan(&mut self, code: u16, release: bool) {
        let needed = if code & 256 != 0 { 2 } else { 1 };
        if self.queue.len() + needed > 256 {
            rg_log!("BLOCKED native keyboard queue overflow");
            self.closed = true;
            return;
        }
        if code & 256 != 0 {
            self.queue.push_back(0xe0);
        }
        self.queue
            .push_back((code as u8 & 127) | if release { 128 } else { 0 });
        self.held[usize::from(code)] = !release;
    }

    /// Takes the pads' held keys; releases old directions before pressing new ones, including
    /// reversals.
    pub(super) fn apply_controller(&mut self, keys: [bool; 512]) {
        self.controller_held = keys;
        for down in [false, true] {
            for code in 1..512 {
                let held = self.keyboard_held[code] || self.controller_held[code];
                if held == down && self.held[code] != held {
                    self.scan(code as u16, !held);
                }
            }
        }
    }

    /// A key from the keyboard; the pad may hold the same key.
    pub(super) fn keyboard(&mut self, code: u16, down: bool, repeat: bool) {
        if !self.focused || code == 0 {
            return;
        }
        let index = usize::from(code);
        self.keyboard_held[index] = down;
        let held = self.keyboard_held[index] || self.controller_held[index];
        if self.held[index] != held || (down && repeat) {
            self.scan(code, !held);
        }
    }
}
