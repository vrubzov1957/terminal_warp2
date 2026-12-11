//! Small spring helpers for the animated chrome.
//!
//! GPUI's `with_animation` restarts from zero when its target changes, which jumps when a pane
//! is opened and closed before the opening animation finishes. These values keep position and
//! velocity and retarget in place. Rendering requests a frame only while a value is still moving,
//! so an idle window spends no frames on decoration.

use std::time::Instant;

use gpui::{SpringConfig, SpringState};

/// Longest simulated step for a spring.
///
/// A spring that sat at its target while the window was idle keeps `last_step` from the last
/// painted frame. When a new target arrives seconds later, integrating that whole gap in one call
/// lands the spring on the new target immediately: the split spring snapped instead of animating,
/// which is why a close sometimes looked instant and sometimes ran its full 180 ms. Clamping the
/// first step to one display frame makes every retarget start from the visible position.
const MAX_SPRING_STEP: f32 = 1.0 / 60.0;

/// Frame-rate independent damped spring for one scalar.
#[derive(Clone, Copy, Debug)]
pub struct SpringValue {
    state: SpringState,
    target: f32,
    config: SpringConfig,
    last_step: Instant,
}

impl SpringValue {
    #[must_use]
    pub fn new(value: f32, config: SpringConfig) -> Self {
        Self {
            state: SpringState {
                position: value,
                velocity: 0.0,
            },
            target: value,
            config,
            last_step: Instant::now(),
        }
    }

    #[must_use]
    pub fn position(&self) -> f32 {
        self.state.position
    }

    /// Move the value immediately, for direct manipulation such as a trackpad gesture.
    ///
    /// The target follows the position so the next `step` does not pull the value back to a
    /// stale target; velocity is cleared because the gesture, not the spring, owns the motion.
    pub fn set_position(&mut self, value: f32) {
        self.state.position = value;
        self.state.velocity = 0.0;
        self.target = value;
    }

    /// Retarget without dropping velocity. Returns `true` when the target actually changed.
    pub fn set_target(&mut self, target: f32, reduce_motion: bool) -> bool {
        if (self.target - target).abs() <= f32::EPSILON {
            return false;
        }
        // A spring that sat at its target while the window was idle must start the new motion
        // from this instant, not integrate the whole idle gap on the first painted frame.
        if self.settled() {
            self.last_step = Instant::now();
        }
        self.target = target;
        if reduce_motion {
            self.state.position = target;
            self.state.velocity = 0.0;
        }
        true
    }

    /// Advance one frame. Returns `true` while the spring has not settled.
    pub fn step(&mut self, reduce_motion: bool) -> bool {
        if reduce_motion {
            self.state.position = self.target;
            self.state.velocity = 0.0;
            return false;
        }
        let now = Instant::now();
        let elapsed = now
            .saturating_duration_since(self.last_step)
            .as_secs_f32()
            .min(0.25);
        self.last_step = now;
        if elapsed <= 0.0 || self.settled() {
            return !self.settled();
        }
        // Integrate the real frame gap in stable 1/60 s chunks. A window that painted slowly
        // (or a test harness that samples every 600 ms) then reaches the same position a 120 Hz
        // window would have reached, instead of moving one frame's worth per visible frame.
        let mut remaining = elapsed;
        let mut moving = true;
        while remaining > 0.0 && moving {
            let delta = remaining.min(MAX_SPRING_STEP);
            moving = self.advance(delta);
            remaining -= delta;
        }
        moving
    }

    /// Integrate one clamped step. Kept separate from `step` so tests can simulate a long idle
    /// gap without sleeping.
    fn advance(&mut self, delta: f32) -> bool {
        self.state = self
            .config
            .step(self.state, self.target, delta.min(MAX_SPRING_STEP));
        !self.settled()
    }

    #[must_use]
    pub fn settled(&self) -> bool {
        (self.state.position - self.target).abs() < 1e-3 && self.state.velocity.abs() < 1e-3
    }

    /// True when the value is close enough to its target that the remaining travel is invisible.
    ///
    /// Used to apply a deferred terminal reflow while the divider is still sliding instead of on
    /// the frame it stops, which is the split-completion jump recorded in iteration 148.
    #[must_use]
    pub fn near_target(&self, epsilon: f32) -> bool {
        (self.state.position - self.target).abs() <= epsilon
    }
}

/// Standard split-pane motion.
///
/// Damping is deliberately above critical (2·√(k·m) ≈ 34.6 for k=300): the two independent
/// child springs start at 1%/99% and meet at 50/50, and any under-damped setting makes the
/// divider cross the centre and come back — the visible "two twitches at the end" of the
/// opening animation. An overdamped spring approaches the centre monotonically and settles in
/// roughly the same 180–200 ms window.
#[must_use]
pub fn split_config() -> SpringConfig {
    SpringConfig::new(300.0, 38.0, 1.0)
}

/// Pane close and maximize-restore motion.
///
/// The split spring is deliberately soft for opening, but its overdamped tail holds the last
/// ~10% of the travel for several hundred milliseconds. On a close that tail reads as a thin
/// empty card lingering at the edge and then jumping when the leaf is removed. This critical
/// spring reaches a pixel of travel in roughly 200 ms without overshooting.
#[must_use]
pub fn close_config() -> SpringConfig {
    SpringConfig::new(1600.0, 80.0, 1.0)
}

/// Focus dimming is quicker and critically damped.
#[must_use]
pub fn focus_config() -> SpringConfig {
    SpringConfig::new(520.0, 48.0, 1.0)
}

/// Floating card morph between the docked slot and the floating rectangle.
///
/// The reference transition is roughly 170–220 ms. Critical damping keeps the card from
/// overshooting the slot on dock; it is slightly softer than `close_config` so a large rectangle
/// change reads as a morph rather than a snap.
#[must_use]
pub fn floating_config() -> SpringConfig {
    SpringConfig::new(420.0, 41.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_gap_does_not_snap_a_retargeted_spring() {
        let mut spring = SpringValue::new(0.0, split_config());
        spring.set_target(1.0, false);
        // A five-second idle gap is simulated as one display frame, not as five seconds of motion.
        spring.advance(5.0);
        assert!(
            spring.position() < 0.1,
            "retarget jumped to {} after a long idle gap",
            spring.position()
        );
        for _ in 0..600 {
            spring.advance(1.0 / 60.0);
        }
        assert!(spring.near_target(0.01));
    }

    #[test]
    fn close_spring_reaches_the_target_without_a_long_tail() {
        let mut spring = SpringValue::new(1.0 / 3.0, close_config());
        spring.set_target(0.0, false);
        let mut elapsed = 0.0_f32;
        while spring.position() > 0.0005 && elapsed < 1.0 {
            spring.advance(1.0 / 60.0);
            elapsed += 1.0 / 60.0;
        }
        assert!(
            elapsed < 0.35,
            "close spring still {:.5} away after {elapsed:.3}s",
            spring.position()
        );
        assert!(spring.position() >= 0.0, "close spring overshot below zero");
    }

    #[test]
    fn floating_spring_crosses_the_morph_in_about_200_ms() {
        let mut spring = SpringValue::new(0.0, floating_config());
        spring.set_target(1.0, false);
        let mut elapsed = 0.0_f32;
        while !spring.near_target(0.01) && elapsed < 1.0 {
            spring.advance(1.0 / 60.0);
            elapsed += 1.0 / 60.0;
        }
        assert!(
            (0.12..=0.35).contains(&elapsed),
            "float morph took {elapsed:.3}s, outside the Rex-like 120–350 ms window"
        );
        assert!(spring.position() >= 0.0 && spring.position() <= 1.0);
    }

    #[test]
    fn split_spring_approaches_the_centre_without_twitching() {
        let config = split_config();
        let mut left = SpringState {
            position: 0.01,
            velocity: 0.0,
        };
        let mut right = SpringState {
            position: 0.99,
            velocity: 0.0,
        };
        let mut previous_left = left.position;
        for _ in 0..240 {
            left = config.step(left, 0.5, 1.0 / 120.0);
            right = config.step(right, 0.5, 1.0 / 120.0);
            assert!(
                left.position <= 0.5 + 1e-3,
                "left child overshot the centre: {}",
                left.position
            );
            assert!(
                left.position >= previous_left - 1e-6,
                "the divider reversed direction near the centre"
            );
            previous_left = left.position;
            assert!(
                (left.position + right.position - 1.0).abs() < 1e-3,
                "independent child springs must keep the divider at a constant pair total"
            );
        }
        assert!(left.position > 0.499 && left.position < 0.501);
        assert!(right.position > 0.499 && right.position < 0.501);
    }
}
