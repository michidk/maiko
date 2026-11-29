use crate::Locked;
use crate::time::{Duration, Instant};
use std::cell::RefCell;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, atomic::AtomicBool};
use std::sync::{
    Mutex,
    atomic::{AtomicU32, Ordering},
};
#[cfg(not(target_arch = "wasm32"))]
use std::thread::{self, JoinHandle};

const STARTUP_STEP: Duration = Duration::from_nanos(1_000_000_000 / 12);

#[derive(Default)]
struct StartupPacer {
    last_step: Option<Instant>,
}

impl StartupPacer {
    fn delay(&mut self, remaining: u32, now: Instant) -> Option<Duration> {
        if remaining == 0 {
            self.last_step = None;
            return None;
        }
        Some(self.last_step.map_or(STARTUP_STEP, |last| {
            (last + STARTUP_STEP).saturating_duration_since(now)
        }))
    }
}

/// Frames after the warm-up ends during which the original's frame-time smoothing is switched off.
const UNSMOOTHED_FRAMES: u32 = 60;

/// What to do with the original's smoothing flag (guest word at loc_1A4654) this frame.
#[derive(Debug, PartialEq, Eq)]
pub enum Smoothing {
    Keep,
    Disable,
    Restore(u32),
}

/// The warm-up is paced at 12 Hz, so the original's smoothed time step starts out believing the
/// game runs at 12 frames per second. A faster renderer then moves everything about three times too
/// fast until the smoothing catches up (seconds on a fast machine). Switching the smoothing off for
/// a short stretch after the warm-up makes the first real frames measure their own duration.
#[derive(Default)]
pub struct SmoothingRelease {
    warming: bool,
    saved: Option<u32>,
    frames_left: u32,
}

impl SmoothingRelease {
    pub fn step(&mut self, remaining: u32, flag: u32) -> Smoothing {
        if remaining != 0 {
            self.warming = true;
            self.frames_left = 0;
            return self
                .saved
                .take()
                .map_or(Smoothing::Keep, Smoothing::Restore);
        }
        if self.warming {
            self.warming = false;
            self.saved = Some(flag);
            self.frames_left = UNSMOOTHED_FRAMES;
            return Smoothing::Disable;
        }
        if self.frames_left > 0 {
            self.frames_left -= 1;
            if self.frames_left == 0 {
                return self
                    .saved
                    .take()
                    .map_or(Smoothing::Keep, Smoothing::Restore);
            }
        }
        Smoothing::Keep
    }
}

/// The game's own frame-time measurement (guest words, see `docs/engine/player.md` "FPS-derived
/// frame scale"): FPS is measured over windows of 18 BIOS ticks and smoothed, and the movement scale
/// is `normal_frame_rate * 256 / FPS`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GuestTiming {
    pub smoothed: i32,
    pub measured: i32,
    pub frames: i32,
    pub baseline: u32,
    pub remainder: i32,
    pub scale: i32,
}

const STALL_MS: u32 = 250;
/// Calls closer together than this belong to one frame (the clock counts whole milliseconds).
const SAME_FRAME_MS: u32 = 3;
/// One frame never counts for more than this: the original's lowest frame rate (`min_frame_rate`).
const LONGEST_FRAME_MS: u32 = 125;
const MIN_FPS: i32 = 6;
const MAX_FPS: i32 = 300;
/// Fixed point for averaged frame times: 1/16 ms.
const SUBMS: u32 = 16;

/// The game derives how far everything moves in an update from an FPS measured over one-second windows
/// and then smoothed, so it lags real frame times: after a load or a menu it runs several times too fast
/// (a stall leaves a tiny measured FPS) or too slow (the smoothed scale climbs back only a few units per
/// update). Instead this feeds it the frame rate of the last few real frames on every update: a short
/// average of real frame times, with stalls and the 12 Hz warm-up left out, written into the measured and
/// smoothed FPS together with the matching scale, and the game's own measurement window is kept empty so
/// it never replaces them.
#[derive(Default)]
pub struct FrameGuard {
    last_ms: Option<u32>,
    was_warm: bool,
    average: Option<u32>,
}

impl FrameGuard {
    /// Called once per game update, before the game measures it. Returns the timing to write back.
    pub fn step(&mut self, warm: bool, now_ms: u32, ticks: u32) -> Option<GuestTiming> {
        let gap = self.last_ms.map_or(0, |last| now_ms.wrapping_sub(last));
        let first = self.last_ms.is_none();
        if !warm && !first && gap < SAME_FRAME_MS {
            // A second call within the same frame: not a frame time of its own.
            return self.average.map(|average| Self::timing(average, ticks));
        }
        self.last_ms = Some(now_ms);
        if warm {
            self.was_warm = true;
            return None;
        }
        // The interval that spans a warm-up or a stall says nothing about the frame rate.
        if first || std::mem::take(&mut self.was_warm) || gap >= STALL_MS {
            return self.average.map(|average| Self::timing(average, ticks));
        }
        let frame = gap.clamp(1, LONGEST_FRAME_MS) * SUBMS;
        let average = self.average.map_or(frame, |average| (average + frame) / 2);
        self.average = Some(average);
        Some(Self::timing(average, ticks))
    }

    fn timing(average: u32, ticks: u32) -> GuestTiming {
        let fps = ((1000 * SUBMS / average.max(1)) as i32).clamp(MIN_FPS, MAX_FPS);
        GuestTiming {
            smoothed: fps,
            measured: fps,
            frames: 0,
            baseline: ticks,
            remainder: 0,
            scale: 3072 / fps,
        }
    }
}

thread_local! {
    pub static FRAME_GUARD: RefCell<FrameGuard> = RefCell::new(FrameGuard::default());
    pub static SMOOTHING: RefCell<SmoothingRelease> = RefCell::new(SmoothingRelease::default());
    static STARTUP_PACER: RefCell<StartupPacer> = RefCell::new(StartupPacer::default());
}

/// Match wall time to the original fixed 12-Hz clock steps during warm-up.
/// Repeated counter resets during loading fades remain paced. Slow frames
/// never create a backlog of steps to catch up on later.
pub fn pace_startup_clock(remaining: u32) {
    STARTUP_PACER.with(|pacer| {
        let mut pacer = pacer.borrow_mut();
        if let Some(delay) = pacer.delay(remaining, Instant::now()) {
            sleep(delay);
            pacer.last_step = Some(Instant::now());
        }
    });
}

fn sleep(delay: Duration) {
    #[cfg(not(target_arch = "wasm32"))]
    thread::sleep(delay);
    // The browser's thread cannot sleep; it runs the page until the time has passed.
    #[cfg(target_arch = "wasm32")]
    {
        let until = Instant::now() + delay;
        while Instant::now() < until {
            crate::os::wait(false);
        }
    }
}

#[unsafe(no_mangle)]
pub static rg_bios_ticks: AtomicU32 = AtomicU32::new(0);

struct Clock {
    began: Instant,
    #[cfg(not(target_arch = "wasm32"))]
    stop: Arc<AtomicBool>,
    #[cfg(not(target_arch = "wasm32"))]
    worker: JoinHandle<()>,
}

/// Brings the BIOS tick count up to date. A browser has no clock thread, so the web build of the
/// game calls this before each of its reads of the count (`tools` text hook) and the host calls it
/// whenever the game asks for a service.
#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
pub extern "C" fn rg_bios_refresh() {
    refresh_ticks();
    // The game polls the count in loops that wait for the next tick.
    crate::os::breathe();
}

#[cfg(target_arch = "wasm32")]
fn refresh_ticks() {
    if let Some(clock) = CLOCK.locked().as_ref() {
        let nanos = clock.began.elapsed().as_nanos() as u64;
        rg_bios_ticks.store(rg_clock_convert(nanos, 1_000_000_000), Ordering::Relaxed);
    }
}
static CLOCK: Mutex<Option<Clock>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "C" fn rg_clock_convert(elapsed: u64, frequency: u64) -> u32 {
    if frequency == 0 || frequency > 1_000_000_000_000 {
        return 0;
    }
    (u128::from(elapsed) * 1_193_182 / u128::from(frequency) / 65_536) as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn rg_clock_start() -> i32 {
    let mut clock = CLOCK.locked();
    if clock.is_some() {
        return 1;
    }
    let began = Instant::now();
    rg_bios_ticks.store(0, Ordering::Relaxed);
    #[cfg(target_arch = "wasm32")]
    {
        *clock = Some(Clock { began });
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let Ok(worker) = thread::Builder::new()
            .name("Redguard BIOS clock".into())
            .spawn(move || {
                while !stopping.load(Ordering::Acquire) {
                    let nanos = began.elapsed().as_nanos() as u64;
                    rg_bios_ticks.store(rg_clock_convert(nanos, 1_000_000_000), Ordering::Relaxed);
                    thread::park_timeout(Duration::from_millis(1));
                }
            })
        else {
            return 0;
        };
        *clock = Some(Clock {
            began,
            stop,
            worker,
        });
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn rg_clock_stop() {
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
    let stopped = CLOCK.locked().take();
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(clock) = stopped {
        clock.stop.store(true, Ordering::Release);
        clock.worker.thread().unpark();
        let _ = clock.worker.join();
    }
}

pub fn rg_clock_milliseconds() -> u32 {
    #[cfg(target_arch = "wasm32")]
    refresh_ticks();
    CLOCK
        .locked()
        .as_ref()
        .map_or(0, |clock| clock.began.elapsed().as_millis() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(guard: &mut FrameGuard, ms: &mut u32, every: u32, count: usize) -> Option<GuestTiming> {
        let mut result = None;
        for _ in 0..count {
            *ms += every;
            result = guard.step(false, *ms, 7);
        }
        result
    }

    #[test]
    fn steady_frames_give_their_own_rate_and_a_clean_window() {
        let mut guard = FrameGuard::default();
        let mut ms = 0;
        let t = run(&mut guard, &mut ms, 20, 10).unwrap();
        assert_eq!((t.measured, t.smoothed, t.scale), (50, 50, 61));
        assert_eq!((t.frames, t.remainder, t.baseline), (0, 0, 7));
    }

    #[test]
    fn calls_within_one_frame_are_not_frames() {
        let mut guard = FrameGuard::default();
        let mut ms = 0;
        run(&mut guard, &mut ms, 20, 10);
        for _ in 0..30 {
            assert_eq!(guard.step(false, ms + 1, 7).unwrap().measured, 50);
        }
    }

    #[test]
    fn a_stall_changes_nothing() {
        let mut guard = FrameGuard::default();
        let mut ms = 0;
        run(&mut guard, &mut ms, 16, 20);
        ms += 3_000; // a menu or a load
        let t = guard.step(false, ms, 9).unwrap();
        assert_eq!(t.measured, 62);
    }

    #[test]
    fn slow_frames_after_a_load_follow_real_time_without_bursting() {
        let mut guard = FrameGuard::default();
        let mut ms = 0;
        run(&mut guard, &mut ms, 16, 20);
        ms += 3_000;
        guard.step(false, ms, 0);
        // the new scene renders at 8 fps for a while: the scale is what 8 fps calls for
        let t = run(&mut guard, &mut ms, 125, 6).unwrap();
        assert_eq!((t.measured, t.scale), (8, 384));
    }

    #[test]
    fn the_warmup_is_left_out() {
        let mut guard = FrameGuard::default();
        for n in 0..12 {
            assert_eq!(guard.step(true, n * 83, 0), None);
        }
        let mut ms = 1000;
        assert_eq!(guard.step(false, ms, 0), None);
        assert_eq!(run(&mut guard, &mut ms, 10, 6).unwrap().measured, 100);
    }

    #[test]
    fn rates_are_clamped_like_the_originals_limits() {
        let mut guard = FrameGuard::default();
        let mut ms = 0;
        assert_eq!(run(&mut guard, &mut ms, 1, 10).unwrap().measured, 300);
        assert_eq!(run(&mut guard, &mut ms, 240, 10).unwrap().measured, 8);
    }

    #[test]
    fn smoothing_is_released_after_warmup_and_restored_once() {
        let mut release = SmoothingRelease::default();
        assert_eq!(release.step(0, 1), Smoothing::Keep);
        assert_eq!(release.step(12, 1), Smoothing::Keep);
        assert_eq!(release.step(1, 1), Smoothing::Keep);
        assert_eq!(release.step(0, 1), Smoothing::Disable);
        for _ in 0..UNSMOOTHED_FRAMES - 1 {
            assert_eq!(release.step(0, 0), Smoothing::Keep);
        }
        assert_eq!(release.step(0, 0), Smoothing::Restore(1));
        assert_eq!(release.step(0, 1), Smoothing::Keep);
    }

    #[test]
    fn a_new_warmup_restores_the_flag_immediately() {
        let mut release = SmoothingRelease::default();
        release.step(3, 1);
        assert_eq!(release.step(0, 1), Smoothing::Disable);
        assert_eq!(release.step(5, 0), Smoothing::Restore(1));
    }

    #[test]
    fn startup_steps_follow_twelve_hz_on_a_fast_renderer() {
        let mut pacer = StartupPacer::default();
        let start = Instant::now();
        let mut now = start;
        for remaining in (1..=12).rev() {
            let delay = pacer.delay(remaining, now).unwrap();
            now += delay;
            pacer.last_step = Some(now);
            if remaining != 1 {
                now += Duration::from_millis(10);
            }
        }
        assert_eq!(now.duration_since(start), STARTUP_STEP * 12);
        assert_eq!(pacer.delay(0, now), None);
    }

    #[test]
    fn loading_fade_resets_do_not_disable_pacing() {
        let mut pacer = StartupPacer::default();
        let start = Instant::now();
        let mut now = start;
        for remaining in [12, 12, 12, 11, 12, 11, 10] {
            now += pacer.delay(remaining, now).unwrap();
            pacer.last_step = Some(now);
        }
        assert_eq!(now.duration_since(start), STARTUP_STEP * 7);
    }

    #[test]
    fn slow_frames_do_not_accumulate_catchup_steps() {
        let mut pacer = StartupPacer::default();
        let start = Instant::now();
        pacer.last_step = Some(start);
        let resumed = start + Duration::from_secs(2);
        assert_eq!(pacer.delay(5, resumed), Some(Duration::ZERO));
        pacer.last_step = Some(resumed);
        assert_eq!(pacer.delay(4, resumed), Some(STARTUP_STEP));
        assert_eq!(pacer.delay(0, resumed), None);
        assert_eq!(pacer.delay(12, resumed), Some(STARTUP_STEP));
    }
    #[test]
    fn bios_rate_and_long_uptime_without_overflow() {
        for (elapsed, frequency, ticks) in [
            (0, 1193182, 0),
            (65535, 1193182, 0),
            (65536, 1193182, 1),
            (1193182, 1193182, 18),
            (3600 * 10000000, 10000000, 65543),
            (30 * 86400 * 10000000, 10000000, 47191280),
        ] {
            assert_eq!(rg_clock_convert(elapsed, frequency), ticks);
        }
        assert_eq!(rg_clock_convert(1, 0), 0);
        assert_eq!(rg_clock_convert(1, 1_000_000_000_001), 0);
    }
    #[test]
    fn shared_clock_stops_restarts_and_measures_elapsed_time() {
        assert_eq!(rg_clock_start(), 1);
        assert_eq!(rg_clock_start(), 1);
        thread::sleep(Duration::from_millis(160));
        assert!(rg_bios_ticks.load(Ordering::Relaxed) > 0);
        assert!(rg_clock_milliseconds() >= 150);
        rg_clock_stop();
        let stopped = rg_bios_ticks.load(Ordering::Relaxed);
        thread::sleep(Duration::from_millis(70));
        assert_eq!(rg_bios_ticks.load(Ordering::Relaxed), stopped);
        assert_eq!(rg_clock_start(), 1);
        rg_clock_stop();
        assert_eq!(rg_clock_milliseconds(), 0);
    }
}
