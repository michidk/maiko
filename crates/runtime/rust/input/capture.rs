use super::InputState;
impl InputState {
    pub(super) fn release_game_input(&mut self) {
        for code in 1..512 {
            if self.held[code] {
                self.scan(code as u16, true);
            }
        }
        self.keyboard_held.fill(false);
        self.controller_held.fill(false);
        self.buttons = 0;
        self.dx = 0;
        self.dy = 0;
        self.known = false;
    }

    pub(super) fn capture(&self, overlay: bool) -> (bool, bool) {
        let free = self.cursor || overlay;
        (
            free || !self.engaged,
            !free && self.focused && self.engaged && cfg!(not(target_arch = "wasm32")),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlay_frees_the_pointer_without_losing_engagement() {
        let state = InputState {
            focused: true,
            engaged: true,
            cursor: false,
            ..Default::default()
        };
        assert_eq!(
            state.capture(false),
            (false, cfg!(not(target_arch = "wasm32")))
        );
        assert_eq!(state.capture(true), (true, false));
        assert_eq!(
            state.capture(false),
            (false, cfg!(not(target_arch = "wasm32")))
        );
    }
}
