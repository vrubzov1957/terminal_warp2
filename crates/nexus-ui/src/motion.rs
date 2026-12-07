//! Small spring helpers for the animated chrome.
//!
//! GPUI's `with_animation` restarts from zero when its target changes, which jumps when a pane
//! is opened and closed before the opening animation finishes. These values keep position and
//! velocity and retarget in place. Rendering requests a frame only while a value is still moving,
//! so an idle window spends no frames on decoration.

use std::time::Instant;

use gpui::{SpringConfig, SpringState};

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

    /// Set both position and target immediately, used when a fresh overlay opens.
    pub fn reset(&mut self, value: f32) {
        self.state = SpringState {
            position: value,
            velocity: 0.0,
        };
        self.target = value;
        self.last_step = Instant::now();
    }

    /// Retarget without dropping velocity. Returns `true` when the target actually changed.
    pub fn set_target(&mut self, target: f32, reduce_motion: bool) -> bool {
        if (self.target - target).abs() <= f32::EPSILON {
            return false;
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
        let delta = now.saturating_duration_since(self.last_step).as_secs_f32();
        self.last_step = now;
        if delta <= 0.0 {
            return !self.settled();
        }
        self.state = self.config.step(self.state, self.target, delta);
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

/// Focus dimming is quicker and critically damped.
#[must_use]
pub fn focus_config() -> SpringConfig {
    SpringConfig::new(520.0, 48.0, 1.0)
}

/// Palette open/close: fast and without overshoot.
#[must_use]
pub fn overlay_config() -> SpringConfig {
    SpringConfig::new(700.0, 60.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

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
