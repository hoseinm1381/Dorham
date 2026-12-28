//! Pure audio gain and volume slider calculations shared by stream controls.
use crate::sound;
use gpui::{Bounds, Pixels};

pub(super) const GAIN: &str = ":local:gain";
pub(super) const OUTPUT: &str = ":local:volume";

// Reserve most of the boosted mic track for ordinary adjustments. A linear
// 0–17,783% track would squeeze the useful 0–250% range into two pixels.
pub(super) fn level_limit(settings: &sound::Settings, key: &str) -> u16 {
    if key == GAIN {
        settings.gain_limit()
    } else {
        settings.volume_limit()
    }
}

pub(super) fn slider_fraction(level: u16, limit: u16) -> f32 {
    if limit == sound::Settings::MAX_GAIN {
        if level <= 250 {
            level as f32 * 0.6 / 250.
        } else {
            0.6 + 0.4 * (level as f32 / 250.).ln() / (limit as f32 / 250.).ln()
        }
    } else {
        level.min(limit) as f32 / limit as f32
    }
}

pub(super) fn volume_from_x(area: Bounds<Pixels>, x: Pixels, limit: u16) -> u16 {
    let position = f32::from(x - area.origin.x) / f32::from(area.size.width).max(1.);
    let f = position.clamp(0., 1.);
    if limit == sound::Settings::MAX_GAIN {
        if f <= 0.6 {
            (250. * f / 0.6).round() as u16
        } else {
            ((250. * (limit as f32 / 250.).powf((f - 0.6) / 0.4)).round() as u16).min(limit)
        }
    } else {
        (f * limit as f32).round() as u16
    }
}

pub(super) fn level_step(key: &str, level: u16, limit: u16, increase: bool) -> u16 {
    if key == GAIN && (level > 250 || level == 250 && increase) {
        let multiplier = 10f32.powf(if increase { 0.5 / 20. } else { -0.5 / 20. });
        return ((level as f32 * multiplier).round() as u16).clamp(250, limit);
    }
    let amount = if matches!(key, GAIN | OUTPUT) { 5 } else { 10 };
    if increase {
        (level + amount).min(if key == GAIN { 250 } else { limit })
    } else {
        level.saturating_sub(amount)
    }
}

pub(super) fn read_level(settings: &sound::Settings, key: &str) -> u16 {
    match key {
        GAIN => settings.gain,
        OUTPUT => settings.volume,
        _ => settings.levels.get(key).copied().unwrap_or(100),
    }
    .min(level_limit(settings, key))
}

pub(super) fn write_level(settings: &mut sound::Settings, key: &str, level: u16) {
    let level = level.min(level_limit(settings, key));
    match key {
        GAIN => settings.gain = level,
        OUTPUT => settings.volume = level,
        _ => {
            settings.levels.insert(key.to_owned(), level);
        }
    }
}
