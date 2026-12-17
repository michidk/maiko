use super::InputState;
/// Where the game picture sits in a window of `window` points: as large as fits, centred, at the
/// game's aspect, as the renderer scales it. Returns x, y, width, height.
pub(super) fn picture(window: (u32, u32), game: (u32, u32)) -> (i64, i64, i64, i64) {
    let (w, h) = (i64::from(window.0), i64::from(window.1));
    let (gw, gh) = (i64::from(game.0.max(1)), i64::from(game.1.max(1)));
    let (mut pw, mut ph) = (w, w * gh / gw);
    if ph > h {
        ph = h;
        pw = h * gw / gh;
    }
    ((w - pw) / 2, (h - ph) / 2, pw.max(1), ph.max(1))
}

impl InputState {
    /// Raw pointer motion in window pixels while locked, scaled to game units like positions.
    pub(super) fn motion(&mut self, window: (u32, u32), dx: f64, dy: f64) {
        if !self.locked || !self.focused || window.0 == 0 || window.1 == 0 {
            return;
        }
        let (_, _, pw, ph) = picture(window, (self.width, self.height));
        let x = self.remainder.0 + dx * f64::from(self.width) / pw as f64;
        let y = self.remainder.1 + dy * f64::from(self.height) / ph as f64;
        self.remainder = (x.fract(), y.fract());
        let (x, y) = (x.trunc() as i32, y.trunc() as i32);
        self.dx = self.dx.wrapping_add(x);
        self.dy = self.dy.wrapping_add(y);
        self.x = (self.x + x).clamp(0, self.width as i32 - 1);
        self.y = (self.y + y).clamp(0, self.height as i32 - 1);
    }

    /// The pointer moved to window pixel (`x`, `y`): the game's position and motion.
    pub(super) fn cursor(&mut self, x: f64, y: f64, size: (u32, u32)) {
        if !self.focused || self.locked || size.0 == 0 || size.1 == 0 {
            return;
        }
        let (px, py, pw, ph) = picture((size.0, size.1), (self.width, self.height));
        let game = |at: f64, start: i64, size: i64, units: u32| {
            ((at as i64 - start) * i64::from(units) / size).clamp(0, i64::from(units) - 1) as i32
        };
        let nx = game(x, px, pw, self.width);
        let ny = game(y, py, ph, self.height);
        if self.known && (self.cursor || self.engaged) {
            self.dx = self.dx.wrapping_add(nx.wrapping_sub(self.x));
            self.dy = self.dy.wrapping_add(ny.wrapping_sub(self.y));
        }
        self.x = nx;
        self.y = ny;
        self.known = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn letterbox_motion_is_clamped_without_a_window() {
        let mut state = InputState {
            focused: true,
            ..Default::default()
        };
        state.cursor(0.0, 0.0, (1920, 1080));
        assert_eq!((state.x, state.y, state.dx, state.dy), (0, 0, 0, 0));
        state.cursor(1919.0, 1079.0, (1920, 1080));
        assert_eq!((state.x, state.y, state.dx, state.dy), (639, 479, 639, 479));
    }
}
