//! Combo display with bounce on increment.

use bevy::prelude::*;

use crate::easing::EaseFunction;
use crate::tween::ScalarTween;

#[derive(Component)]
pub struct ComboDisplay {
    pub last_combo: u32,
    bounce: ScalarTween,
}

impl Default for ComboDisplay {
    fn default() -> Self {
        Self {
            last_combo: 0,
            bounce: ScalarTween::new(1.0, 1.0, 200.0, EaseFunction::OutQuint),
        }
    }
}

impl ComboDisplay {
    pub fn set_combo(&mut self, combo: u32) {
        if combo > self.last_combo && combo > 0 {
            self.bounce.reset(1.3, 1.0, 200.0, EaseFunction::OutQuint);
        }
        self.last_combo = combo;
    }

    pub fn tick(&mut self, delta_ms: f32) {
        if !self.bounce.finished {
            self.bounce.tick(delta_ms);
        }
    }

    pub fn scale(&self) -> f32 {
        self.bounce.value()
    }

    /// Bounce scale under the motion policy: Reduced pins the combo number
    /// at 1.0 (the count itself still updates).
    pub fn scale_with(&self, decision: crate::MotionDecision) -> f32 {
        match decision {
            crate::MotionDecision::Full => self.bounce.value(),
            crate::MotionDecision::Reduced => 1.0,
        }
    }
}

pub fn sync_combo_display(
    combo_value: u32,
    time: Res<Time>,
    mut q: Query<(&mut ComboDisplay, &mut Text)>,
) {
    let delta = time.delta_secs() * 1000.0;
    for (mut display, mut text) in &mut q {
        display.set_combo(combo_value);
        display.tick(delta);
        let next = format!("{}x", display.last_combo);
        // Equality guard: unconditional Text writes re-shape every frame and
        // leak glyph atlases (see typography.rs).
        if text.0 != next {
            *text = Text::new(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combo_bounce_on_increase() {
        let mut d = ComboDisplay::default();
        d.set_combo(10);
        assert!(!d.bounce.finished);
    }

    #[test]
    fn reduced_motion_pins_scale_but_keeps_count() {
        let mut d = ComboDisplay::default();
        d.set_combo(10);
        assert!(d.scale_with(crate::MotionDecision::Full) > 1.0);
        assert_eq!(d.scale_with(crate::MotionDecision::Reduced), 1.0);
        assert_eq!(d.last_combo, 10);
    }
}
