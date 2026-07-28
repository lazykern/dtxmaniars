//! Stable, Bevy-free metadata and mutation rules for persisted settings.

use crate::{
    play_speed_multiplier, BdGroup, Config, CyGroup, DamageLevel, FailMode, FtGroup, HhGroup,
    HitSoundPriority, LaneDisplay, PromptSourceMode, TextScale, BGM_ADJUST_CLAMP_MS,
    INPUT_OFFSET_CLAMP_MS, PLAY_SPEED_MAX, PLAY_SPEED_MIN,
};

/// Stable identity for a persisted application setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(usize)]
pub enum SettingId {
    Vsync,
    PerfInfo,
    Metronome,
    BgaImages,
    ChartMovie,
    BgaOpacity,
    MovieOpacity,
    TextScale,
    ReduceMotion,
    ReduceFlashes,
    BackgroundMotion,
    PromptSource,
    ScrollSpeed,
    InputOffset,
    BgmOffset,
    PlaySpeed,
    FailMode,
    DamageSeverity,
    LaneDisplay,
    BgmSound,
    DrumHitSound,
    MasterVolume,
    BgmVolume,
    DrumVolume,
    CyRdGroup,
    HhGroup,
    FtGroup,
    BdGroup,
    CymbalFree,
    MutingLp,
    HhPriority,
    FtPriority,
    CyPriority,
    LpPriority,
    PolyphonicSounds,
}

impl SettingId {
    /// Stable section-qualified key used by settings navigation and deep links.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Vsync => "system.vsync",
            Self::PerfInfo => "system.perf-info",
            Self::Metronome => "system.metronome",
            Self::BgaImages => "system.bga-images",
            Self::ChartMovie => "system.chart-movie",
            Self::BgaOpacity => "system.bga-opacity",
            Self::MovieOpacity => "system.movie-opacity",
            Self::TextScale => "accessibility.text-scale",
            Self::ReduceMotion => "accessibility.reduce-motion",
            Self::ReduceFlashes => "accessibility.reduce-flashes",
            Self::BackgroundMotion => "accessibility.background-motion",
            Self::PromptSource => "accessibility.prompt-source",
            Self::ScrollSpeed => "gameplay.scroll-speed",
            Self::InputOffset => "gameplay.input-offset",
            Self::BgmOffset => "gameplay.bgm-offset",
            Self::PlaySpeed => "gameplay.play-speed",
            Self::FailMode => "gameplay.fail-mode",
            Self::DamageSeverity => "gameplay.damage-severity",
            Self::LaneDisplay => "gameplay.lane-display",
            Self::BgmSound => "audio.bgm-sound",
            Self::DrumHitSound => "audio.drum-hit-sound",
            Self::MasterVolume => "audio.master-volume",
            Self::BgmVolume => "audio.bgm-volume",
            Self::DrumVolume => "audio.drum-volume",
            Self::CyRdGroup => "drums.cy-rd-group",
            Self::HhGroup => "drums.hh-group",
            Self::FtGroup => "drums.ft-group",
            Self::BdGroup => "drums.bd-group",
            Self::CymbalFree => "drums.cymbal-free",
            Self::MutingLp => "drums.muting-lp",
            Self::HhPriority => "drums.hh-priority",
            Self::FtPriority => "drums.ft-priority",
            Self::CyPriority => "drums.cy-priority",
            Self::LpPriority => "drums.lp-priority",
            Self::PolyphonicSounds => "drums.polyphonic-sounds",
        }
    }
}

/// Persisted config domain owning a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingGroup {
    System,
    Accessibility,
    Gameplay,
    Audio,
    Drums,
}

/// Presentation and adjustment metadata for a setting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SettingKind {
    Toggle,
    Choice {
        values: &'static [&'static str],
    },
    Stepper {
        min: f32,
        max: f32,
        step: f32,
        coarse_step: f32,
    },
    Slider {
        min: f32,
        max: f32,
        step: f32,
        coarse_step: f32,
    },
}

/// Metadata plus the only mutation rules for one persisted setting.
#[derive(Clone, Copy)]
pub struct SettingDescriptor {
    pub id: SettingId,
    pub label: &'static str,
    pub description: &'static str,
    pub keywords: &'static [&'static str],
    pub group: SettingGroup,
    pub kind: SettingKind,
    pub value: fn(&Config) -> String,
    pub adjust: fn(&mut Config, i32),
    pub raw: fn(&Config) -> f32,
    pub set_raw: fn(&mut Config, f32),
    pub reset: fn(&mut Config, &Config),
}

/// A persisted numeric value that does not satisfy its descriptor limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigValidationError {
    pub id: SettingId,
    pub message: String,
}

const fn toggle_kind() -> SettingKind {
    SettingKind::Toggle
}

const fn slider_kind(min: f32, max: f32, step: f32) -> SettingKind {
    SettingKind::Slider {
        min,
        max,
        step,
        coarse_step: step * 10.0,
    }
}

fn noop_raw(_: &Config) -> f32 {
    0.0
}

fn noop_set(_: &mut Config, _: f32) {}

fn bool_label(value: bool) -> &'static str {
    if value {
        "On"
    } else {
        "Off"
    }
}

fn cycle_index<T: Copy + PartialEq>(values: &[T], current: T, direction: i32) -> usize {
    let current = values
        .iter()
        .position(|value| *value == current)
        .unwrap_or_default() as i32;
    (current + direction).rem_euclid(values.len() as i32) as usize
}

fn lane_display_label(value: LaneDisplay) -> &'static str {
    match value {
        LaneDisplay::AllOn => "All On",
        LaneDisplay::Half => "Half",
        LaneDisplay::LineOff => "Lines Off",
        LaneDisplay::AllOff => "All Off",
    }
}

fn cy_label(value: CyGroup) -> &'static str {
    match value {
        CyGroup::Separate => "Separate",
        CyGroup::Common => "Common",
    }
}

fn hh_label(value: HhGroup) -> &'static str {
    match value {
        HhGroup::SeparateAll => "All Separate",
        HhGroup::HhAndLc => "HH vs LC",
        HhGroup::HhAndHo => "HH vs HO",
        HhGroup::CommonAll => "All Common",
    }
}

fn ft_label(value: FtGroup) -> &'static str {
    match value {
        FtGroup::Separate => "Separate",
        FtGroup::Common => "Common",
    }
}

fn bd_label(value: BdGroup) -> &'static str {
    match value {
        BdGroup::Separate => "All Separate",
        BdGroup::BdAndLbd => "BD+LBD",
        BdGroup::PedalsOnly => "Pedals Only",
        BdGroup::AllBd => "All BD",
    }
}

fn priority_label(value: HitSoundPriority) -> &'static str {
    match value {
        HitSoundPriority::ChipOverPad => "Chip > Pad",
        HitSoundPriority::PadOverChip => "Pad > Chip",
    }
}

/// Complete descriptor table, ordered by [`SettingId`] discriminant.
pub static SETTING_DESCRIPTORS: [SettingDescriptor; 35] = [
    SettingDescriptor {
        id: SettingId::Vsync,
        label: "VSync",
        description:
            "Lock framerate to display refresh. Reduces tearing; adds up to one frame of latency.",
        keywords: &["display", "framerate", "tearing", "latency"],
        group: SettingGroup::System,
        kind: toggle_kind(),
        value: |c| bool_label(c.system.vsync).to_string(),
        adjust: |c, _| c.system.vsync ^= true,
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.system.vsync = d.system.vsync,
    },
    SettingDescriptor {
        id: SettingId::PerfInfo,
        label: "Perf Info",
        description: "Show an FPS / frame-time overlay.",
        keywords: &["fps", "frame time", "performance", "overlay"],
        group: SettingGroup::System,
        kind: toggle_kind(),
        value: |c| bool_label(c.system.show_perf_info).to_string(),
        adjust: |c, _| c.system.show_perf_info ^= true,
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.system.show_perf_info = d.system.show_perf_info,
    },
    SettingDescriptor {
        id: SettingId::Metronome,
        label: "Metronome",
        description: "Play a click on every beat during gameplay.",
        keywords: &["click", "beat", "tempo"],
        group: SettingGroup::System,
        kind: toggle_kind(),
        value: |c| bool_label(c.system.metronome).to_string(),
        adjust: |c, _| c.system.metronome ^= true,
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.system.metronome = d.system.metronome,
    },
    SettingDescriptor {
        id: SettingId::BgaImages,
        label: "BGA Images",
        description: "Show background images defined by the chart (#BMP) during gameplay.",
        keywords: &["bga", "bmp", "background", "images"],
        group: SettingGroup::System,
        kind: toggle_kind(),
        value: |c| bool_label(c.system.bga_enabled).to_string(),
        adjust: |c, _| c.system.bga_enabled ^= true,
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.system.bga_enabled = d.system.bga_enabled,
    },
    SettingDescriptor {
        id: SettingId::ChartMovie,
        label: "Chart Movie",
        description: "Play background movies defined by the chart (#AVI) behind lanes and HUD.",
        keywords: &["avi", "movie", "video", "background"],
        group: SettingGroup::System,
        kind: toggle_kind(),
        value: |c| bool_label(c.system.movie_enabled).to_string(),
        adjust: |c, _| c.system.movie_enabled ^= true,
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.system.movie_enabled = d.system.movie_enabled,
    },
    SettingDescriptor {
        id: SettingId::BgaOpacity,
        label: "BGA Opacity",
        description: "Opacity of the chart's background image layers (#BMP).",
        keywords: &["bga", "bmp", "alpha", "transparency"],
        group: SettingGroup::System,
        kind: slider_kind(0.0, 255.0, 1.0),
        value: |c| {
            format!(
                "{}%",
                (c.system.bg_alpha as f32 / 255.0 * 100.0).round() as i32
            )
        },
        adjust: |c, d| c.system.bg_alpha = (c.system.bg_alpha as i32 + d * 13).clamp(0, 255) as u8,
        raw: |c| c.system.bg_alpha as f32,
        set_raw: |c, v| c.system.bg_alpha = v.round().clamp(0.0, 255.0) as u8,
        reset: |c, d| c.system.bg_alpha = d.system.bg_alpha,
    },
    SettingDescriptor {
        id: SettingId::MovieOpacity,
        label: "Movie Opacity",
        description: "Opacity of the chart's background movie playback (#AVI).",
        keywords: &["avi", "movie", "alpha", "transparency"],
        group: SettingGroup::System,
        kind: slider_kind(0.0, 255.0, 1.0),
        value: |c| {
            format!(
                "{}%",
                (c.system.movie_alpha as f32 / 255.0 * 100.0).round() as i32
            )
        },
        adjust: |c, d| {
            c.system.movie_alpha = (c.system.movie_alpha as i32 + d * 13).clamp(0, 255) as u8
        },
        raw: |c| c.system.movie_alpha as f32,
        set_raw: |c, v| c.system.movie_alpha = v.round().clamp(0.0, 255.0) as u8,
        reset: |c, d| c.system.movie_alpha = d.system.movie_alpha,
    },
    SettingDescriptor {
        id: SettingId::TextScale,
        label: "Text Scale",
        description: "Scale player-facing labels and controls without changing gameplay geometry.",
        keywords: &["text", "font", "size", "readability"],
        group: SettingGroup::Accessibility,
        kind: SettingKind::Choice {
            values: &["Standard", "Large", "Extra Large"],
        },
        value: |c| match c.accessibility.text_scale {
            TextScale::Standard => "Standard".to_string(),
            TextScale::Large => "Large".to_string(),
            TextScale::XLarge => "Extra Large".to_string(),
        },
        adjust: |c, d| {
            let values = [TextScale::Standard, TextScale::Large, TextScale::XLarge];
            c.accessibility.text_scale =
                values[cycle_index(&values, c.accessibility.text_scale, d)];
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.accessibility.text_scale = d.accessibility.text_scale,
    },
    SettingDescriptor {
        id: SettingId::ReduceMotion,
        label: "Reduce Motion",
        description: "Shorten transitions and suppress non-essential interface animation.",
        keywords: &["animation", "motion", "transitions"],
        group: SettingGroup::Accessibility,
        kind: toggle_kind(),
        value: |c| bool_label(c.accessibility.reduce_motion).to_string(),
        adjust: |c, _| c.accessibility.reduce_motion ^= true,
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.accessibility.reduce_motion = d.accessibility.reduce_motion,
    },
    SettingDescriptor {
        id: SettingId::ReduceFlashes,
        label: "Reduce Flashes",
        description: "Replace bright flashes with lower-contrast outlined feedback.",
        keywords: &["flashes", "contrast", "feedback"],
        group: SettingGroup::Accessibility,
        kind: toggle_kind(),
        value: |c| bool_label(c.accessibility.reduce_flashes).to_string(),
        adjust: |c, _| c.accessibility.reduce_flashes ^= true,
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.accessibility.reduce_flashes = d.accessibility.reduce_flashes,
    },
    SettingDescriptor {
        id: SettingId::BackgroundMotion,
        label: "Background Motion",
        description: "Allow decorative parallax, movies, and authored background panning.",
        keywords: &["background", "parallax", "movies", "panning"],
        group: SettingGroup::Accessibility,
        kind: toggle_kind(),
        value: |c| bool_label(c.accessibility.background_motion).to_string(),
        adjust: |c, _| c.accessibility.background_motion ^= true,
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.accessibility.background_motion = d.accessibility.background_motion,
    },
    SettingDescriptor {
        id: SettingId::PromptSource,
        label: "Prompt Source",
        description: "Choose which input source navigation prompts display.",
        keywords: &["prompts", "icons", "keyboard", "mouse", "midi", "gamepad"],
        group: SettingGroup::Accessibility,
        kind: SettingKind::Choice {
            values: &["Automatic", "Keyboard", "Mouse", "MIDI Kit", "Gamepad"],
        },
        value: |c| match c.accessibility.prompt_source {
            PromptSourceMode::Automatic => "Automatic".to_string(),
            PromptSourceMode::Keyboard => "Keyboard".to_string(),
            PromptSourceMode::Mouse => "Mouse".to_string(),
            PromptSourceMode::MidiKit => "MIDI Kit".to_string(),
            PromptSourceMode::Gamepad => "Gamepad".to_string(),
        },
        adjust: |c, d| {
            let values = [
                PromptSourceMode::Automatic,
                PromptSourceMode::Keyboard,
                PromptSourceMode::Mouse,
                PromptSourceMode::MidiKit,
                PromptSourceMode::Gamepad,
            ];
            c.accessibility.prompt_source =
                values[cycle_index(&values, c.accessibility.prompt_source, d)];
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.accessibility.prompt_source = d.accessibility.prompt_source,
    },
    SettingDescriptor {
        id: SettingId::ScrollSpeed,
        label: "Scroll Speed",
        description: "Note scroll speed multiplier during gameplay.",
        keywords: &["notes", "scroll", "speed", "multiplier"],
        group: SettingGroup::Gameplay,
        kind: slider_kind(0.5, 9.0, 0.5),
        value: |c| format!("{:.1}x", c.gameplay.scroll_speed),
        adjust: |c, d| {
            c.gameplay.scroll_speed = (c.gameplay.scroll_speed + 0.5 * d as f32).clamp(0.5, 9.0)
        },
        raw: |c| c.gameplay.scroll_speed,
        set_raw: |c, v| c.gameplay.scroll_speed = v.clamp(0.5, 9.0),
        reset: |c, d| c.gameplay.scroll_speed = d.gameplay.scroll_speed,
    },
    SettingDescriptor {
        id: SettingId::InputOffset,
        label: "Input Offset",
        description: "Shift the judgement clock to compensate for input lag, in milliseconds.",
        keywords: &["input", "timing", "latency", "calibration", "offset"],
        group: SettingGroup::Gameplay,
        kind: slider_kind(
            -(INPUT_OFFSET_CLAMP_MS as f32),
            INPUT_OFFSET_CLAMP_MS as f32,
            1.0,
        ),
        value: |c| format!("{:+} ms", c.gameplay.input_offset_ms),
        adjust: |c, d| {
            c.gameplay.input_offset_ms = (c.gameplay.input_offset_ms + d)
                .clamp(-INPUT_OFFSET_CLAMP_MS, INPUT_OFFSET_CLAMP_MS)
        },
        raw: |c| c.gameplay.input_offset_ms as f32,
        set_raw: |c, v| {
            c.gameplay.input_offset_ms =
                (v.round() as i32).clamp(-INPUT_OFFSET_CLAMP_MS, INPUT_OFFSET_CLAMP_MS)
        },
        reset: |c, d| c.gameplay.input_offset_ms = d.gameplay.input_offset_ms,
    },
    SettingDescriptor {
        id: SettingId::BgmOffset,
        label: "BGM Offset",
        description: "Shift background music timing relative to notes, in milliseconds.",
        keywords: &["bgm", "music", "timing", "sync", "offset"],
        group: SettingGroup::Gameplay,
        kind: slider_kind(
            -(BGM_ADJUST_CLAMP_MS as f32),
            BGM_ADJUST_CLAMP_MS as f32,
            1.0,
        ),
        value: |c| format!("{:+} ms", c.gameplay.bgm_adjust_ms),
        adjust: |c, d| {
            c.gameplay.bgm_adjust_ms =
                (c.gameplay.bgm_adjust_ms + d).clamp(-BGM_ADJUST_CLAMP_MS, BGM_ADJUST_CLAMP_MS)
        },
        raw: |c| c.gameplay.bgm_adjust_ms as f32,
        set_raw: |c, v| {
            c.gameplay.bgm_adjust_ms =
                (v.round() as i32).clamp(-BGM_ADJUST_CLAMP_MS, BGM_ADJUST_CLAMP_MS)
        },
        reset: |c, d| c.gameplay.bgm_adjust_ms = d.gameplay.bgm_adjust_ms,
    },
    SettingDescriptor {
        id: SettingId::PlaySpeed,
        label: "Play Speed",
        description: "Chart playback speed multiplier (0.5x-2.0x); affects both notes and audio.",
        keywords: &["playback", "speed", "rate", "tempo"],
        group: SettingGroup::Gameplay,
        kind: SettingKind::Stepper {
            min: PLAY_SPEED_MIN as f32,
            max: PLAY_SPEED_MAX as f32,
            step: 1.0,
            coarse_step: 10.0,
        },
        value: |c| format!("{:.2}x", play_speed_multiplier(c.gameplay.play_speed)),
        adjust: |c, d| {
            c.gameplay.play_speed = (c.gameplay.play_speed as i32 + d)
                .clamp(PLAY_SPEED_MIN as i32, PLAY_SPEED_MAX as i32)
                as u8
        },
        raw: |c| c.gameplay.play_speed as f32,
        set_raw: |c, v| {
            c.gameplay.play_speed =
                v.round()
                    .clamp(PLAY_SPEED_MIN as f32, PLAY_SPEED_MAX as f32) as u8
        },
        reset: |c, d| c.gameplay.play_speed = d.gameplay.play_speed,
    },
    SettingDescriptor {
        id: SettingId::FailMode,
        label: "Fail Mode",
        description:
            "Standard ends the stage at zero life. No Fail is assisted and never saves records.",
        keywords: &["fail", "life", "gauge", "assist"],
        group: SettingGroup::Gameplay,
        kind: SettingKind::Choice {
            values: &["Standard", "No Fail"],
        },
        value: |c| match c.gameplay.fail_mode() {
            FailMode::Standard => "Standard".to_string(),
            FailMode::NoFail => "No Fail".to_string(),
        },
        adjust: |c, _| {
            c.gameplay.set_fail_mode(match c.gameplay.fail_mode() {
                FailMode::Standard => FailMode::NoFail,
                FailMode::NoFail => FailMode::Standard,
            })
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.gameplay.stage_failed_enabled = d.gameplay.stage_failed_enabled,
    },
    SettingDescriptor {
        id: SettingId::DamageSeverity,
        label: "Damage Severity",
        description: "How much life is lost per miss while Fail Mode is Standard.",
        keywords: &["damage", "life", "gauge", "miss"],
        group: SettingGroup::Gameplay,
        kind: SettingKind::Choice {
            values: &["Small", "Normal", "High"],
        },
        value: |c| {
            let label = c.gameplay.damage_level.label();
            if c.gameplay.fail_mode() == FailMode::NoFail {
                format!("{label} (inactive)")
            } else {
                label.to_string()
            }
        },
        adjust: |c, d| {
            if c.gameplay.fail_mode() != FailMode::NoFail {
                let values = [DamageLevel::Small, DamageLevel::Normal, DamageLevel::High];
                c.gameplay.damage_level = values[cycle_index(&values, c.gameplay.damage_level, d)];
            }
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.gameplay.damage_level = d.gameplay.damage_level,
    },
    SettingDescriptor {
        id: SettingId::LaneDisplay,
        label: "Lane Display",
        description: "Toggle visibility of lane backgrounds and bar/beat lines.",
        keywords: &["lanes", "lines", "background", "visibility"],
        group: SettingGroup::Gameplay,
        kind: SettingKind::Choice {
            values: &["All On", "Half", "Lines Off", "All Off"],
        },
        value: |c| lane_display_label(c.gameplay.lane_display).to_string(),
        adjust: |c, d| {
            let values = LaneDisplay::all();
            c.gameplay.lane_display = values[cycle_index(&values, c.gameplay.lane_display, d)];
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.gameplay.lane_display = d.gameplay.lane_display,
    },
    SettingDescriptor {
        id: SettingId::BgmSound,
        label: "BGM Sound",
        description: "Play chart background music.",
        keywords: &["bgm", "music", "sound"],
        group: SettingGroup::Audio,
        kind: toggle_kind(),
        value: |c| bool_label(c.audio.bgm_enabled).to_string(),
        adjust: |c, _| c.audio.bgm_enabled ^= true,
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.audio.bgm_enabled = d.audio.bgm_enabled,
    },
    SettingDescriptor {
        id: SettingId::DrumHitSound,
        label: "Drum Hit Sound",
        description: "Play a sound when a drum pad is hit.",
        keywords: &["drum", "hit", "sound", "pad"],
        group: SettingGroup::Audio,
        kind: toggle_kind(),
        value: |c| bool_label(c.audio.drum_sound_enabled).to_string(),
        adjust: |c, _| c.audio.drum_sound_enabled ^= true,
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.audio.drum_sound_enabled = d.audio.drum_sound_enabled,
    },
    SettingDescriptor {
        id: SettingId::MasterVolume,
        label: "Master Volume",
        description: "Overall output volume.",
        keywords: &["master", "volume", "output", "level"],
        group: SettingGroup::Audio,
        kind: slider_kind(0.0, 1.0, 0.05),
        value: |c| format!("{}%", (c.audio.master_volume * 100.0).round() as i32),
        adjust: |c, d| {
            c.audio.master_volume = (c.audio.master_volume + 0.05 * d as f32).clamp(0.0, 1.0)
        },
        raw: |c| c.audio.master_volume,
        set_raw: |c, v| c.audio.master_volume = v.clamp(0.0, 1.0),
        reset: |c, d| c.audio.master_volume = d.audio.master_volume,
    },
    SettingDescriptor {
        id: SettingId::BgmVolume,
        label: "BGM Volume",
        description: "Chart background music volume.",
        keywords: &["bgm", "music", "volume", "level"],
        group: SettingGroup::Audio,
        kind: slider_kind(0.0, 1.0, 0.05),
        value: |c| format!("{}%", (c.audio.bgm_volume * 100.0).round() as i32),
        adjust: |c, d| c.audio.bgm_volume = (c.audio.bgm_volume + 0.05 * d as f32).clamp(0.0, 1.0),
        raw: |c| c.audio.bgm_volume,
        set_raw: |c, v| c.audio.bgm_volume = v.clamp(0.0, 1.0),
        reset: |c, d| c.audio.bgm_volume = d.audio.bgm_volume,
    },
    SettingDescriptor {
        id: SettingId::DrumVolume,
        label: "Drum Volume",
        description: "Drum hit sound volume.",
        keywords: &["drum", "hit", "volume", "level"],
        group: SettingGroup::Audio,
        kind: slider_kind(0.0, 1.0, 0.05),
        value: |c| format!("{}%", (c.audio.drum_volume * 100.0).round() as i32),
        adjust: |c, d| {
            c.audio.drum_volume = (c.audio.drum_volume + 0.05 * d as f32).clamp(0.0, 1.0)
        },
        raw: |c| c.audio.drum_volume,
        set_raw: |c, v| c.audio.drum_volume = v.clamp(0.0, 1.0),
        reset: |c, d| c.audio.drum_volume = d.audio.drum_volume,
    },
    SettingDescriptor {
        id: SettingId::CyRdGroup,
        label: "CY/RD Group",
        description: "Whether the CY and RD pads trigger separate or shared chip sounds.",
        keywords: &["cymbal", "ride", "group", "chip"],
        group: SettingGroup::Drums,
        kind: SettingKind::Choice {
            values: &["Separate", "Common"],
        },
        value: |c| cy_label(c.drums.cy_group).to_string(),
        adjust: |c, d| {
            let values = CyGroup::all();
            c.drums.cy_group = values[cycle_index(&values, c.drums.cy_group, d)];
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.drums.cy_group = d.drums.cy_group,
    },
    SettingDescriptor {
        id: SettingId::HhGroup,
        label: "HH Group",
        description: "How hi-hat, left-cymbal and open-hi-hat pads are grouped for chip playback.",
        keywords: &["hi-hat", "left cymbal", "open", "group"],
        group: SettingGroup::Drums,
        kind: SettingKind::Choice {
            values: &["All Separate", "HH vs LC", "HH vs HO", "All Common"],
        },
        value: |c| hh_label(c.drums.hh_group).to_string(),
        adjust: |c, d| {
            let values = HhGroup::all();
            c.drums.hh_group = values[cycle_index(&values, c.drums.hh_group, d)];
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.drums.hh_group = d.drums.hh_group,
    },
    SettingDescriptor {
        id: SettingId::FtGroup,
        label: "FT Group",
        description: "Whether floor tom and low tom pads trigger separate or shared chip sounds.",
        keywords: &["floor tom", "low tom", "group", "chip"],
        group: SettingGroup::Drums,
        kind: SettingKind::Choice {
            values: &["Separate", "Common"],
        },
        value: |c| ft_label(c.drums.ft_group).to_string(),
        adjust: |c, d| {
            let values = FtGroup::all();
            c.drums.ft_group = values[cycle_index(&values, c.drums.ft_group, d)];
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.drums.ft_group = d.drums.ft_group,
    },
    SettingDescriptor {
        id: SettingId::BdGroup,
        label: "BD Group",
        description: "How bass drum and pedal pads are grouped for chip playback.",
        keywords: &["bass drum", "pedal", "group", "chip"],
        group: SettingGroup::Drums,
        kind: SettingKind::Choice {
            values: &["All Separate", "BD+LBD", "Pedals Only", "All BD"],
        },
        value: |c| bd_label(c.drums.bd_group).to_string(),
        adjust: |c, d| {
            let values = BdGroup::all();
            c.drums.bd_group = values[cycle_index(&values, c.drums.bd_group, d)];
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.drums.bd_group = d.drums.bd_group,
    },
    SettingDescriptor {
        id: SettingId::CymbalFree,
        label: "Cymbal Free",
        description: "Allow cymbal pads to be hit freely without a matching chip on the chart.",
        keywords: &["cymbal", "free", "pad", "chip"],
        group: SettingGroup::Drums,
        kind: toggle_kind(),
        value: |c| bool_label(c.drums.cymbal_free).to_string(),
        adjust: |c, _| c.drums.cymbal_free ^= true,
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.drums.cymbal_free = d.drums.cymbal_free,
    },
    SettingDescriptor {
        id: SettingId::MutingLp,
        label: "Muting LP",
        description: "Let hi-hat close and left pedal hits silence ringing hi-hat sounds.",
        keywords: &["muting", "left pedal", "hi-hat", "choke"],
        group: SettingGroup::Drums,
        kind: toggle_kind(),
        value: |c| bool_label(c.drums.muting_lp).to_string(),
        adjust: |c, _| c.drums.muting_lp ^= true,
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.drums.muting_lp = d.drums.muting_lp,
    },
    SettingDescriptor {
        id: SettingId::HhPriority,
        label: "HH Priority",
        description: "Whether chip or pad sound wins when both would play for hi-hat hits.",
        keywords: &["hi-hat", "priority", "chip", "pad"],
        group: SettingGroup::Drums,
        kind: SettingKind::Choice {
            values: &["Chip > Pad", "Pad > Chip"],
        },
        value: |c| priority_label(c.drums.hit_sound_priority_hh).to_string(),
        adjust: |c, d| {
            let values = HitSoundPriority::all();
            c.drums.hit_sound_priority_hh =
                values[cycle_index(&values, c.drums.hit_sound_priority_hh, d)];
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.drums.hit_sound_priority_hh = d.drums.hit_sound_priority_hh,
    },
    SettingDescriptor {
        id: SettingId::FtPriority,
        label: "FT Priority",
        description: "Whether chip or pad sound wins when both would play for floor tom hits.",
        keywords: &["floor tom", "priority", "chip", "pad"],
        group: SettingGroup::Drums,
        kind: SettingKind::Choice {
            values: &["Chip > Pad", "Pad > Chip"],
        },
        value: |c| priority_label(c.drums.hit_sound_priority_ft).to_string(),
        adjust: |c, d| {
            let values = HitSoundPriority::all();
            c.drums.hit_sound_priority_ft =
                values[cycle_index(&values, c.drums.hit_sound_priority_ft, d)];
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.drums.hit_sound_priority_ft = d.drums.hit_sound_priority_ft,
    },
    SettingDescriptor {
        id: SettingId::CyPriority,
        label: "CY Priority",
        description: "Whether chip or pad sound wins when both would play for cymbal hits.",
        keywords: &["cymbal", "priority", "chip", "pad"],
        group: SettingGroup::Drums,
        kind: SettingKind::Choice {
            values: &["Chip > Pad", "Pad > Chip"],
        },
        value: |c| priority_label(c.drums.hit_sound_priority_cy).to_string(),
        adjust: |c, d| {
            let values = HitSoundPriority::all();
            c.drums.hit_sound_priority_cy =
                values[cycle_index(&values, c.drums.hit_sound_priority_cy, d)];
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.drums.hit_sound_priority_cy = d.drums.hit_sound_priority_cy,
    },
    SettingDescriptor {
        id: SettingId::LpPriority,
        label: "LP Priority",
        description: "Whether chip or pad sound wins when both would play for left-pedal hits.",
        keywords: &["left pedal", "priority", "chip", "pad"],
        group: SettingGroup::Drums,
        kind: SettingKind::Choice {
            values: &["Chip > Pad", "Pad > Chip"],
        },
        value: |c| priority_label(c.drums.hit_sound_priority_lp).to_string(),
        adjust: |c, d| {
            let values = HitSoundPriority::all();
            c.drums.hit_sound_priority_lp =
                values[cycle_index(&values, c.drums.hit_sound_priority_lp, d)];
        },
        raw: noop_raw,
        set_raw: noop_set,
        reset: |c, d| c.drums.hit_sound_priority_lp = d.drums.hit_sound_priority_lp,
    },
    SettingDescriptor {
        id: SettingId::PolyphonicSounds,
        label: "Polyphonic Sounds",
        description: "Maximum simultaneous drum hit sounds (1-8).",
        keywords: &["polyphony", "simultaneous", "sounds", "voices"],
        group: SettingGroup::Drums,
        kind: SettingKind::Stepper {
            min: 1.0,
            max: 8.0,
            step: 1.0,
            coarse_step: 10.0,
        },
        value: |c| c.drums.polyphonic_sounds.to_string(),
        adjust: |c, d| {
            c.drums.polyphonic_sounds = (c.drums.polyphonic_sounds as i32 + d).clamp(1, 8) as u8
        },
        raw: |c| c.drums.polyphonic_sounds as f32,
        set_raw: |c, v| c.drums.polyphonic_sounds = v.round().clamp(1.0, 8.0) as u8,
        reset: |c, d| c.drums.polyphonic_sounds = d.drums.polyphonic_sounds,
    },
];

/// Look up a descriptor by stable identity.
pub const fn descriptor(id: SettingId) -> &'static SettingDescriptor {
    &SETTING_DESCRIPTORS[id as usize]
}

/// Validate persisted numeric settings without mutating or writing them.
pub fn validate_config(config: &Config) -> Result<(), Vec<ConfigValidationError>> {
    let errors = SETTING_DESCRIPTORS
        .iter()
        .filter_map(|descriptor| {
            let (min, max) = match descriptor.kind {
                SettingKind::Stepper { min, max, .. } | SettingKind::Slider { min, max, .. } => {
                    (min, max)
                }
                SettingKind::Toggle | SettingKind::Choice { .. } => return None,
            };
            let value = (descriptor.raw)(config);
            (!value.is_finite() || value < min || value > max).then(|| ConfigValidationError {
                id: descriptor.id,
                message: format!(
                    "{} must be finite and within {min}..={max}; got {value}",
                    descriptor.label
                ),
            })
        })
        .collect::<Vec<_>>();

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn validation_rejects_non_finite_and_out_of_range_numeric_values() {
        let mut config = Config::default();
        config.gameplay.scroll_speed = f32::NAN;
        config.audio.master_volume = 1.5;

        let errors = validate_config(&config).expect_err("invalid numeric settings must fail");

        assert!(errors
            .iter()
            .any(|error| error.id == SettingId::ScrollSpeed));
        assert!(errors
            .iter()
            .any(|error| error.id == SettingId::MasterVolume));
    }

    #[test]
    fn ids_and_keys_are_unique_and_stable() {
        let ids = SETTING_DESCRIPTORS
            .iter()
            .map(|item| item.id)
            .collect::<BTreeSet<_>>();
        let keys = SETTING_DESCRIPTORS
            .iter()
            .map(|item| item.id.key())
            .collect::<BTreeSet<_>>();
        assert_eq!(SETTING_DESCRIPTORS.len(), 35);
        assert_eq!(ids.len(), SETTING_DESCRIPTORS.len());
        assert_eq!(keys.len(), SETTING_DESCRIPTORS.len());
        assert_eq!(SettingId::ScrollSpeed.key(), "gameplay.scroll-speed");
        assert_eq!(SettingId::PromptSource.key(), "accessibility.prompt-source");
    }

    #[test]
    fn raw_set_and_adjust_share_the_same_clamp() {
        let item = descriptor(SettingId::InputOffset);
        let mut config = Config::default();
        (item.set_raw)(&mut config, 999.0);
        assert_eq!(config.gameplay.input_offset_ms, INPUT_OFFSET_CLAMP_MS);
        for _ in 0..1_000 {
            (item.adjust)(&mut config, -1);
        }
        assert_eq!(config.gameplay.input_offset_ms, -INPUT_OFFSET_CLAMP_MS);
    }

    #[test]
    fn reset_restores_only_the_described_value() {
        let item = descriptor(SettingId::MasterVolume);
        let defaults = Config::default();
        let mut config = defaults.clone();
        config.audio.master_volume = 0.1;
        config.audio.bgm_volume = 0.2;
        (item.reset)(&mut config, &defaults);
        assert_eq!(config.audio.master_volume, defaults.audio.master_volume);
        assert_eq!(config.audio.bgm_volume, 0.2);
    }

    #[test]
    fn descriptor_lookup_matches_every_id() {
        for item in &SETTING_DESCRIPTORS {
            assert_eq!(descriptor(item.id).id, item.id);
        }
    }

    #[test]
    fn slider_metadata_keeps_legacy_steps_and_explicit_coarse_steps() {
        assert_eq!(
            descriptor(SettingId::ScrollSpeed).kind,
            SettingKind::Slider {
                min: 0.5,
                max: 9.0,
                step: 0.5,
                coarse_step: 5.0,
            }
        );
        assert_eq!(
            descriptor(SettingId::BgaOpacity).kind,
            SettingKind::Slider {
                min: 0.0,
                max: 255.0,
                step: 1.0,
                coarse_step: 10.0,
            }
        );
        assert_eq!(
            descriptor(SettingId::MasterVolume).kind,
            SettingKind::Slider {
                min: 0.0,
                max: 1.0,
                step: 0.05,
                coarse_step: 0.5,
            }
        );
    }
}
