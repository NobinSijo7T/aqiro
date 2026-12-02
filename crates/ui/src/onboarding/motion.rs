use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Easing {
    CubicOut,
    QuintOut,
    BackOutSoft,
}

impl Easing {
    pub fn sample(self, raw_t: f32) -> f32 {
        let t = raw_t.clamp(0.0, 1.0);
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }
        match self {
            Self::CubicOut => {
                let inv = 1.0 - t;
                1.0 - inv * inv * inv
            }
            Self::QuintOut => {
                let inv = 1.0 - t;
                1.0 - inv * inv * inv * inv * inv
            }
            Self::BackOutSoft => {
                // Restrained overshoot (~1.015 peak) for calm spring-like settle
                let c1 = 0.68;
                let c3 = c1 + 1.0;
                let tm = t - 1.0;
                1.0 + c3 * tm * tm * tm + c1 * tm * tm
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TimelineTrack {
    pub delay_secs: f32,
    pub duration_secs: f32,
    pub easing: Easing,
}

impl TimelineTrack {
    pub const fn new(delay_secs: f32, duration_secs: f32, easing: Easing) -> Self {
        Self {
            delay_secs,
            duration_secs,
            easing,
        }
    }

    pub fn progress(self, elapsed_secs: f32, reduced_motion: bool) -> f32 {
        if reduced_motion {
            let fade_dur = 0.16_f32;
            return ((elapsed_secs - (self.delay_secs * 0.25)) / fade_dur).clamp(0.0, 1.0);
        }
        if self.duration_secs <= 0.0 {
            return if elapsed_secs >= self.delay_secs {
                1.0
            } else {
                0.0
            };
        }
        let raw = (elapsed_secs - self.delay_secs) / self.duration_secs;
        self.easing.sample(raw)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TrackValues {
    pub opacity: f32,
    pub offset_y: f32,
    pub scale: f32,
}

pub struct WelcomeTimeline {
    started_at: Instant,
    pub parallax_x: f32,
    pub parallax_y: f32,
}

impl Default for WelcomeTimeline {
    fn default() -> Self {
        Self::new()
    }
}

impl WelcomeTimeline {
    pub const TOTAL_INTRO_SECS: f32 = 1.15;

    pub const BG_FADE: TimelineTrack = TimelineTrack::new(0.00, 0.45, Easing::CubicOut);
    pub const BG_SCALE: TimelineTrack = TimelineTrack::new(0.00, 1.15, Easing::QuintOut);
    pub const LOGO_REVEAL: TimelineTrack = TimelineTrack::new(0.12, 0.40, Easing::QuintOut);
    pub const WORDMARK_REVEAL: TimelineTrack = TimelineTrack::new(0.22, 0.40, Easing::QuintOut);
    pub const HEADLINE_REVEAL: TimelineTrack = TimelineTrack::new(0.32, 0.44, Easing::QuintOut);
    pub const BODY_REVEAL: TimelineTrack = TimelineTrack::new(0.44, 0.40, Easing::CubicOut);
    pub const CTA_REVEAL: TimelineTrack = TimelineTrack::new(0.56, 0.46, Easing::BackOutSoft);

    pub fn new() -> Self {
        Self {
            started_at: Instant::now(),
            parallax_x: 0.0,
            parallax_y: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.started_at = Instant::now();
        self.parallax_x = 0.0;
        self.parallax_y = 0.0;
    }

    pub fn elapsed_secs(&self) -> f32 {
        self.started_at.elapsed().as_secs_f32()
    }

    pub fn is_intro_active(&self, reduced_motion: bool) -> bool {
        let limit = if reduced_motion {
            0.35
        } else {
            Self::TOTAL_INTRO_SECS
        };
        self.elapsed_secs() < limit
    }

    pub fn update_parallax(&mut self, norm_x: f32, norm_y: f32, reduced_motion: bool) {
        if reduced_motion {
            self.parallax_x = 0.0;
            self.parallax_y = 0.0;
            return;
        }
        let target_x = (norm_x.clamp(-1.0, 1.0)) * -7.0;
        let target_y = (norm_y.clamp(-1.0, 1.0)) * -4.5;
        self.parallax_x += (target_x - self.parallax_x) * 0.14;
        self.parallax_y += (target_y - self.parallax_y) * 0.14;
    }

    pub fn bg_values(&self, reduced_motion: bool) -> TrackValues {
        let elapsed = self.elapsed_secs();
        let fade = Self::BG_FADE.progress(elapsed, reduced_motion);
        let scale_p = Self::BG_SCALE.progress(elapsed, reduced_motion);
        let scale = if reduced_motion {
            1.0
        } else {
            1.045 - 0.045 * scale_p
        };
        TrackValues {
            opacity: fade,
            offset_y: 0.0,
            scale,
        }
    }

    pub fn sample_element(
        &self,
        track: TimelineTrack,
        travel_y: f32,
        start_scale: f32,
        reduced_motion: bool,
    ) -> TrackValues {
        let p = track.progress(self.elapsed_secs(), reduced_motion);
        if reduced_motion {
            return TrackValues {
                opacity: p,
                offset_y: 0.0,
                scale: 1.0,
            };
        }
        TrackValues {
            opacity: p.clamp(0.0, 1.0),
            offset_y: travel_y * (1.0 - p),
            scale: start_scale + (1.0 - start_scale) * p,
        }
    }
}

pub struct ScreenTransition {
    started_at: Instant,
    direction: f32,
}

impl Default for ScreenTransition {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl ScreenTransition {
    pub const DURATION_SECS: f32 = 0.24;

    pub fn new(direction: f32) -> Self {
        Self {
            started_at: Instant::now(),
            direction,
        }
    }

    pub fn is_active(&self) -> bool {
        self.started_at.elapsed().as_secs_f32() < Self::DURATION_SECS
    }

    pub fn sample(&self, reduced_motion: bool) -> (f32, f32) {
        let raw = (self.started_at.elapsed().as_secs_f32() / Self::DURATION_SECS).clamp(0.0, 1.0);
        let p = Easing::QuintOut.sample(raw);
        let offset_x = if reduced_motion {
            0.0
        } else {
            14.0 * self.direction * (1.0 - p)
        };
        (p, offset_x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timeline_starts_at_zero_and_settles_at_one() {
        let t = WelcomeTimeline::CTA_REVEAL;
        assert_eq!(t.progress(0.0, false), 0.0);
        assert_eq!(t.progress(2.0, false), 1.0);
    }

    #[test]
    fn reduced_motion_collapses_positional_travel() {
        let tl = WelcomeTimeline::new();
        let vals = tl.sample_element(WelcomeTimeline::HEADLINE_REVEAL, 18.0, 0.96, true);
        assert_eq!(vals.offset_y, 0.0);
        assert_eq!(vals.scale, 1.0);
    }
}
