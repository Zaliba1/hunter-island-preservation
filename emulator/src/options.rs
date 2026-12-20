/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Parsing and management of user-configurable options, e.g. for input methods.

use crate::gles::GLESImplementation;
use crate::window::{DeviceFamily, DeviceOrientation};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, ToSocketAddrs};
use std::num::NonZeroU32;
use std::path::PathBuf;

pub const OPTIONS_HELP: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/OPTIONS_HELP.txt"));

/// Game controller button for `--button-to-touch=` option.
#[derive(Copy, Clone, Hash, PartialEq, Eq, Debug)]
pub enum Button {
    DPadLeft,
    DPadUp,
    DPadRight,
    DPadDown,
    Start,
    A,
    B,
    X,
    Y,
    LeftShoulder,
}

/// Struct containing all user-configurable options.
#[derive(Clone)]
pub struct Options {
    pub fullscreen: bool,
    pub integer_scaling: bool,
    pub upscale: crate::gles::present::UpscaleMode,
    pub device_family: Option<DeviceFamily>,
    pub initial_orientation: DeviceOrientation,
    /// An explicit CLI orientation takes precedence over bundle auto-detection.
    pub explicit_initial_orientation: bool,
    pub scale_hack: NonZeroU32,
    /// Opt-in 2x screen/layer scale for GLES Retina applications.
    pub experimental_retina: bool,
    pub deadzone: f32,
    pub analog_stick_tilt_controls: bool,
    pub x_tilt_range: f32,
    pub y_tilt_range: f32,
    pub x_tilt_offset: f32,
    pub y_tilt_offset: f32,
    pub button_to_touch: HashMap<Button, (f32, f32)>,
    pub dpad_to_touch: Option<(f32, f32, f32, f32)>,
    pub stick_to_touch: Option<(f32, f32, f32, f32)>,
    pub stabilize_virtual_cursor: Option<(f32, f32)>,
    pub gles1_implementation: Option<GLESImplementation>,
    pub direct_memory_access: bool,
    pub gdb_listen_addrs: Option<Vec<SocketAddr>>,
    pub preferred_languages: Option<Vec<String>>,
    pub headless: bool,
    pub print_fps: bool,
    /// Opt-in, bounded guest-present interval and scheduler telemetry.
    pub runtime_metrics: bool,
    pub capture_frames: bool,
    pub diagnostic_taps: Vec<DiagnosticTap>,
    /// Opt-in guest test control via a bounded file in the emulator temp dir.
    pub live_test_taps: bool,
    // Shared between the game and UIKit paths so the same test tap cannot be
    // accepted twice when a modal sheet stops or restarts EAGL presentation.
    pub(crate) last_live_tap: Option<u64>,
    pub(crate) last_test_present: Option<std::time::Instant>,
    pub(crate) modal_test_taps: usize,
    /// Nonstandard compatibility for legacy games that send NSNumber's
    /// unsignedIntValue to a numeric NSString. Disabled for normal iOS behavior.
    pub legacy_string_unsigned_int: bool,
    /// Legacy compatibility: defer uniquely owned texture deletes to their GL sharegroup.
    pub legacy_deferred_texture_deletes: bool,
    pub hunter_hd_textures: bool,
    pub zalibas_expansion: bool,
    pub expansion_copy_campaign: Option<bool>,
    pub hunter_gravestone_codes: bool,
    pub hunter_rare_dragons: bool,
    pub hunter_silver_exchange: bool,
    pub hunter_hardmode_v6: bool,
    pub hunter_roguelike: bool,
    pub hunter_xp_share: bool,
    pub hunter_additional_arena: bool,
    pub hunter_no_arena_cooldown: bool,
    pub hunter_test_save: bool,
    pub hunter_level1_save: bool,
    pub hunter_triple99_save: bool,
    pub fps_limit: Option<f64>,
    pub force_composition: bool,
    pub network_access: bool,
    pub popup_errors: bool,
    pub dumping_options: DumpingOptions,
    pub dumping_file: PathBuf,
    pub ignore_gl_errors: bool,
    pub experimental_gles2: bool,
    pub zero_stack_after_guest_to_host_call: Option<u32>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            fullscreen: false,
            integer_scaling: false,
            upscale: crate::gles::present::UpscaleMode::default(),
            device_family: None,
            initial_orientation: DeviceOrientation::Portrait,
            explicit_initial_orientation: false,
            scale_hack: NonZeroU32::new(1).unwrap(),
            experimental_retina: false,
            analog_stick_tilt_controls: true,
            deadzone: 0.1,
            x_tilt_range: 60.0,
            y_tilt_range: 60.0,
            x_tilt_offset: 0.0,
            y_tilt_offset: 0.0,
            button_to_touch: HashMap::new(),
            dpad_to_touch: None,
            stick_to_touch: None,
            stabilize_virtual_cursor: None,
            gles1_implementation: None,
            direct_memory_access: true,
            gdb_listen_addrs: None,
            preferred_languages: None,
            headless: false,
            print_fps: false,
            runtime_metrics: false,
            capture_frames: false,
            diagnostic_taps: Vec::new(),
            live_test_taps: false,
            last_live_tap: None,
            last_test_present: None,
            modal_test_taps: 0,
            legacy_string_unsigned_int: false,
            legacy_deferred_texture_deletes: false,
            hunter_hd_textures: false,
            zalibas_expansion: false,
            expansion_copy_campaign: None,
            hunter_gravestone_codes: false,
            hunter_rare_dragons: false,
            hunter_silver_exchange: false,
            hunter_hardmode_v6: false,
            hunter_roguelike: false,
            hunter_xp_share: false,
            hunter_additional_arena: false,
            hunter_no_arena_cooldown: false,
            hunter_test_save: false,
            hunter_level1_save: false,
            hunter_triple99_save: false,
            fps_limit: Some(60.0), // Original iPhone is 60Hz and uses v-sync,
            force_composition: false,
            network_access: false,
            popup_errors: true,
            dumping_options: Default::default(),
            dumping_file: crate::paths::user_data_base_path().join("DUMP.txt"),
            ignore_gl_errors: false,
            experimental_gles2: false,
            zero_stack_after_guest_to_host_call: None,
        }
    }
}

impl Options {
    /// Live diagnostics retain pending gestures and their +60-frame capture,
    /// while retiring completed inputs before accepting another bounded tap.
    #[cfg(feature = "diagnostic-live-cycles")]
    pub(crate) fn retire_completed_diagnostic_taps(&mut self, frame: u64) {
        self.diagnostic_taps
            .retain(|tap| tap.frame.saturating_add(60) >= frame);
    }
    /// Parse the command-line argument syntax for an option. Returns `Ok(true)`
    /// if the option was valid and has been applied, or `Ok(false)` if the
    /// option was not recognized.
    pub fn parse_argument(&mut self, arg: &str) -> Result<bool, String> {
        fn parse_degrees(arg: &str, name: &str) -> Result<f32, String> {
            let arg: f32 = arg
                .parse()
                .map_err(|_| format!("Value for {name} is invalid"))?;
            if !arg.is_finite() || !(-360.0..=360.0).contains(&arg) {
                return Err(format!("Value for {name} is out of range"));
            }
            Ok(arg)
        }

        if arg == "--fullscreen" {
            self.fullscreen = true;
        } else if arg == "--integer-scaling" {
            self.integer_scaling = true;
        } else if let Some(value) = arg.strip_prefix("--upscale=") {
            use crate::gles::present::UpscaleMode;
            self.upscale = match value {
                "bilinear" => UpscaleMode::Bilinear,
                "fsr" => UpscaleMode::Fsr,
                "fsr-sharpened" => UpscaleMode::FsrSharpened,
                "anime4k" => UpscaleMode::Anime4K,
                "fsrcnnx" => UpscaleMode::Fsrcnnx,
                _ => return Err(format!("Unsupported output filter: {value}")),
            };
        } else if arg == "--portrait" {
            self.initial_orientation = DeviceOrientation::Portrait;
            self.explicit_initial_orientation = true;
        } else if arg == "--upside-down" {
            self.initial_orientation = DeviceOrientation::PortraitUpsideDown;
            self.explicit_initial_orientation = true;
        } else if arg == "--landscape-left" {
            self.initial_orientation = DeviceOrientation::LandscapeLeft;
            self.explicit_initial_orientation = true;
        } else if arg == "--landscape-right" {
            self.initial_orientation = DeviceOrientation::LandscapeRight;
            self.explicit_initial_orientation = true;
        } else if let Some(value) = arg.strip_prefix("--device-family=") {
            let parsed =
                DeviceFamily::try_from(value).map_err(|_| "Invalid device family".to_string())?;
            self.device_family = Some(parsed);
        } else if arg == "--experimental-retina" {
            self.experimental_retina = true;
        } else if let Some(value) = arg.strip_prefix("--scale-hack=") {
            self.scale_hack = value
                .parse()
                .map_err(|_| "Invalid scale hack factor".to_string())?;
        } else if arg == "--disable-analog-stick-tilt-controls" {
            self.analog_stick_tilt_controls = false;
        } else if let Some(value) = arg.strip_prefix("--deadzone=") {
            self.deadzone = parse_degrees(value, "deadzone")?;
        } else if let Some(value) = arg.strip_prefix("--x-tilt-range=") {
            self.x_tilt_range = parse_degrees(value, "X tilt range")?;
        } else if let Some(value) = arg.strip_prefix("--y-tilt-range=") {
            self.y_tilt_range = parse_degrees(value, "Y tilt range")?;
        } else if let Some(value) = arg.strip_prefix("--x-tilt-offset=") {
            self.x_tilt_offset = parse_degrees(value, "X tilt offset")?;
        } else if let Some(value) = arg.strip_prefix("--y-tilt-offset=") {
            self.y_tilt_offset = parse_degrees(value, "Y tilt offset")?;
        } else if let Some(values) = arg.strip_prefix("--button-to-touch=") {
            let (button, coords) = values
                .split_once(',')
                .ok_or_else(|| "--button-to-touch= requires three values".to_string())?;
            let (x, y) = coords
                .split_once(',')
                .ok_or_else(|| "--button-to-touch= requires three values".to_string())?;
            let button = match button {
                "DPadLeft" => Ok(Button::DPadLeft),
                "DPadUp" => Ok(Button::DPadUp),
                "DPadRight" => Ok(Button::DPadRight),
                "DPadDown" => Ok(Button::DPadDown),
                "Start" => Ok(Button::Start),
                "A" => Ok(Button::A),
                "B" => Ok(Button::B),
                "X" => Ok(Button::X),
                "Y" => Ok(Button::Y),
                "LeftShoulder" => Ok(Button::LeftShoulder),
                _ => Err("Invalid button for --button-to-touch=".to_string()),
            }?;
            let x: f32 = x
                .parse()
                .map_err(|_| "Invalid X co-ordinate for --button-to-touch=".to_string())?;
            let y: f32 = y
                .parse()
                .map_err(|_| "Invalid Y co-ordinate for --button-to-touch=".to_string())?;
            self.button_to_touch.insert(button, (x, y));
        } else if let Some(values) = arg.strip_prefix("--stick-to-touch=") {
            let nums: [f32; 4] = values
                .split(',')
                .map(|s| s.parse::<f32>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "invalid --stick-to-touch".to_string())?
                .try_into()
                .map_err(|_| "--stick-to-touch= requires four values".to_string())?;

            self.stick_to_touch = Some((nums[0], nums[1], nums[2], nums[3]));
        } else if let Some(values) = arg.strip_prefix("--dpad-to-touch=") {
            let nums: [f32; 4] = values
                .split(',')
                .map(|s| s.parse::<f32>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "invalid --dpad-to-touch".to_string())?
                .try_into()
                .map_err(|_| "--dpad-to-touch= requires four values".to_string())?;

            self.dpad_to_touch = Some((nums[0], nums[1], nums[2], nums[3]));
        } else if let Some(value) = arg.strip_prefix("--stabilize-virtual-cursor=") {
            let (smoothing_strength, sticky_radius) = value
                .split_once(',')
                .ok_or_else(|| "--stabilize-virtual-cursor= requires two values".to_string())?;
            let smoothing_strength: f32 = smoothing_strength
                .parse()
                .ok()
                .filter(|&s| s >= 0.0)
                .ok_or_else(|| {
                    "Invalid smoothing strength for --stabilize-virtual-cursor=".to_string()
                })?;
            let sticky_radius: f32 = sticky_radius
                .parse()
                .ok()
                .filter(|&s| s >= 0.0)
                .ok_or_else(|| {
                    "Invalid sticky radius for --stabilize-virtual-cursor=".to_string()
                })?;
            self.stabilize_virtual_cursor = Some((smoothing_strength, sticky_radius));
        } else if let Some(value) = arg.strip_prefix("--gles1=") {
            self.gles1_implementation = Some(
                GLESImplementation::from_short_name(value)
                    .map_err(|_| "Unrecognized --gles1= value".to_string())?,
            );
        } else if arg == "--disable-direct-memory-access" {
            self.direct_memory_access = false;
        } else if let Some(address) = arg.strip_prefix("--gdb=") {
            let addrs = address
                .to_socket_addrs()
                .map_err(|e| format!("Could not resolve GDB server listen address: {e}"))?
                .collect();
            self.gdb_listen_addrs = Some(addrs);
        } else if let Some(value) = arg.strip_prefix("--preferred-languages=") {
            self.preferred_languages = Some(value.split(',').map(ToOwned::to_owned).collect());
        } else if arg == "--headless" {
            self.headless = true;
            // Can't show the dialog box when headless!
            self.popup_errors = false;
        } else if arg == "--hunter-hd-textures" {
            self.hunter_hd_textures = true;
        } else if arg == "--live-test-taps" {
            self.live_test_taps = true;
        } else if arg == "--hunter-no-arena-cooldown" {
            self.hunter_no_arena_cooldown = true;
        } else if arg == "--hunter-test-save" {
            self.hunter_test_save = true;
        } else if arg == "--hunter-level1-save" {
            self.hunter_level1_save = true;
        } else if arg == "--hunter-triple99-save" {
            self.hunter_triple99_save = true;
        } else if arg == "--hunter-silver-exchange" {
            self.hunter_silver_exchange = true;
        } else if matches!(arg, "--hunter-hardmode-v6" | "--hunter-hardmode-v2") {
            self.hunter_hardmode_v6 = true;
        } else if arg == "--hunter-xp-share" {
            self.hunter_xp_share = true;
        } else if arg == "--hunter-roguelike" {
            self.hunter_roguelike = true;
        } else if arg == "--hunter-additional-arena-fights" {
            self.hunter_additional_arena = true;
        } else if arg == "--expansion-copy-campaign" || arg == "--expansion-new-campaign" {
            self.expansion_copy_campaign = Some(arg == "--expansion-copy-campaign");
        } else if arg == "--zalibas-expansion" {
            self.zalibas_expansion = true;
        } else if arg == "--hunter-gravestone-codes" {
            self.hunter_gravestone_codes = true;
        } else if arg == "--hunter-rare-dragons" {
            self.hunter_rare_dragons = true;
        } else if arg == "--legacy-string-unsigned-int" {
            self.legacy_string_unsigned_int = true;
        } else if arg == "--legacy-deferred-texture-deletes" {
            self.legacy_deferred_texture_deletes = true;
        } else if let Some(value) = arg.strip_prefix("--test-tap=") {
            let tap = parse_diagnostic_tap(value)?;
            // CLI options are reapplied after app defaults. Replaying the
            // exact same diagnostic must not schedule a second touch.
            if !self
                .diagnostic_taps
                .iter()
                .any(|other| other.frame == tap.frame && other.x == tap.x && other.y == tap.y)
            {
                if self.diagnostic_taps.len() >= 64
                    || self
                        .diagnostic_taps
                        .iter()
                        .any(|other| other.frame.abs_diff(tap.frame) <= 6)
                {
                    return Err("Too many or overlapping diagnostic taps".into());
                }
                self.diagnostic_taps.push(tap);
            }
        } else if arg == "--capture-frames" {
            self.capture_frames = true;
        } else if arg == "--print-fps" {
            self.print_fps = true;
        } else if arg == "--runtime-metrics" {
            self.runtime_metrics = true;
        } else if let Some(value) = arg.strip_prefix("--fps-limit=") {
            if value == "off" {
                self.fps_limit = None;
            } else {
                let limit: f64 = value
                    .parse()
                    .ok()
                    .filter(|&v| v > 0.0)
                    .ok_or_else(|| "Invalid value for --fps-limit=".to_string())?;
                self.fps_limit = Some(limit);
            }
        } else if arg == "--force-composition" {
            self.force_composition = true;
        } else if arg == "--allow-network-access" {
            self.network_access = true;
        } else if arg == "--no-error-popup" {
            self.popup_errors = false;
        } else if let Some(values) = arg.strip_prefix("--dump=") {
            self.dumping_options = parse_dump_options(values)?;
        } else if let Some(path) = arg.strip_prefix("--dump-file=") {
            self.dumping_file = crate::paths::user_data_base_path().join(path);
        } else if arg == "--ignore-gl-errors" {
            self.ignore_gl_errors = true;
        } else if arg == "--experimental-gles2" {
            self.experimental_gles2 = true;
        } else if let Some(value) = arg.strip_prefix("--zero-stack-after-guest-to-host-call=") {
            self.zero_stack_after_guest_to_host_call = Some(value.parse().map_err(|_| {
                "Invalid value for --zero-stack-after-guest-to-host-call=".to_string()
            })?);
        } else {
            return Ok(false);
        };
        Ok(true)
    }
}

/// Try to get app-specific options from a file.
///
/// Returns [Ok] if there is no error when reading the file, otherwise [Err].
/// The [Ok] value is a [Some] with the options if they could be found, or
/// [None] if no options were found for this app.
pub fn get_options_from_file<F: Read>(file: F, app_id: &str) -> Result<Option<String>, String> {
    let file = BufReader::new(file);
    for (line_no, line) in BufRead::lines(file).enumerate() {
        // Line numbering usually starts from 1
        let line_no = line_no + 1;

        let line = line.map_err(|e| format!("Error while reading line {line_no}: {e}"))?;

        // # for single-line comments
        let line = if let Some((rest, _)) = line.split_once('#') {
            rest
        } else {
            &line
        };

        // Empty/all-comment lines ignored
        let line = line.trim();
        if line.is_empty() {
            continue;
        }

        let (line_app_id, line_options) = line.split_once(':').ok_or_else(|| format!("Line {line_no} is not a comment and is missing a colon (:) to separate the app ID from the options"))?;
        let line_app_id = line_app_id.trim();

        if line_app_id != app_id {
            continue;
        }

        let line_options = line_options.trim();
        if line_options.is_empty() {
            return Ok(None);
        } else {
            return Ok(Some(line_options.to_string()));
        }
    }
    Ok(None)
}

#[derive(Default, Clone)]
pub struct DumpingOptions {
    pub linking_info: bool,
    pub symbols: bool,
}

impl DumpingOptions {
    /// Check if any of the dumping options are active.
    pub fn any(&self) -> bool {
        self.linking_info || self.symbols
    }
}

fn parse_dump_options(options: &str) -> Result<DumpingOptions, String> {
    let mut dumping_options = DumpingOptions::default();
    for opt in options.split(",") {
        if opt == "linking-info" {
            // Dumps linked symbols, classes and selectors for the given app
            dumping_options.linking_info = true;
        } else if opt == "symbols" {
            // Dumps touchHLE provided symbols and exits
            dumping_options.symbols = true;
        } else {
            return Err(format!("Unrecognized option {opt} for --dump=..."));
        }
    }
    Ok(dumping_options)
}

/// Explicit integration-test input, in unrotated device points, never OS input.
#[derive(Clone, Copy, Debug)]
pub struct DiagnosticTap {
    pub frame: u64,
    pub x: f32,
    pub y: f32,
}
impl Options {
    pub(crate) fn new_live_tap(&mut self) -> Option<DiagnosticTap> {
        if !self.live_test_taps || self.diagnostic_taps.len() + self.modal_test_taps >= 64 {
            return None;
        }
        let mut text = String::new();
        std::fs::File::open("temp/live-test-tap.txt").ok()?
            .take(129).read_to_string(&mut text).ok()?;
        if text.len() > 128 { return None; }
        let tap = parse_diagnostic_tap(text.trim()).ok()?;
        if self.last_live_tap == Some(tap.frame) { return None; }
        self.last_live_tap = Some(tap.frame);
        Some(tap)
    }
}

pub(crate) fn parse_diagnostic_tap(value: &str) -> Result<DiagnosticTap, String> {
    let parts: Vec<_> = value.split(',').collect();
    if parts.len() != 3 {
        return Err("--test-tap needs frame,x,y".into());
    }
    let frame: u64 = parts[0].parse().map_err(|_| "Invalid tap frame")?;
    let x: f32 = parts[1].parse().map_err(|_| "Invalid tap x")?;
    let y: f32 = parts[2].parse().map_err(|_| "Invalid tap y")?;
    if !(1..=1_000_000).contains(&frame)
        || !x.is_finite()
        || !y.is_finite()
        || !(0.0..=4096.0).contains(&x)
        || !(0.0..=4096.0).contains(&y)
    {
        return Err("Tap frame or coordinates outside diagnostic limits".into());
    }
    Ok(DiagnosticTap { frame, x, y })
}
#[test]
fn legacy_and_current_hardmode_flags_enable_only_v6() {
    for flag in ["--hunter-hardmode-v6", "--hunter-hardmode-v2"] {
        let mut options = Options::default();
        assert!(!options.hunter_hardmode_v6);
        assert!(options.parse_argument(flag).unwrap());
        assert!(options.hunter_hardmode_v6);
        assert!(!options.hunter_roguelike);
    }
}

#[cfg(test)]
mod diagnostic_tap_tests {
    #[cfg(feature = "diagnostic-live-cycles")]
    #[test]
    fn long_live_sessions_keep_pending_gestures_without_exhausting_capacity() {
        let mut options = super::Options::default();
        for frame in (100..=6400).step_by(100) {
            options
                .parse_argument(&format!("--test-tap={frame},10,20"))
                .unwrap();
        }
        assert!(options.parse_argument("--test-tap=6500,10,20").is_err());
        options.retire_completed_diagnostic_taps(160);
        assert_eq!(options.diagnostic_taps.len(), 64); // capture for frame 100 still pending
        options.retire_completed_diagnostic_taps(161);
        options.parse_argument("--test-tap=6500,10,20").unwrap();
        assert_eq!(options.diagnostic_taps.len(), 64);
        for frame in (6600..=50_000).step_by(100) {
            options.retire_completed_diagnostic_taps(frame);
            options
                .parse_argument(&format!("--test-tap={frame},10,20"))
                .unwrap();
            assert!(options.diagnostic_taps.len() <= 2);
        }
    }
    #[test]
    fn explicit_taps_validate_coordinates_timing_and_nonoverlap() {
        let mut options = super::Options::default();
        options.parse_argument("--test-tap=300,160,312").unwrap();
        options.parse_argument("--test-tap=300,160,312").unwrap();
        assert_eq!(options.diagnostic_taps.len(), 1);
        let tap = options.diagnostic_taps[0];
        assert_eq!((tap.frame, tap.x, tap.y), (300, 160.0, 312.0));
        assert!(options.parse_argument("--test-tap=306,160,312").is_err());
        for raw in [
            "0,1,1",
            "1,NaN,1",
            "1,1,inf",
            "1,-1,2",
            "1,5000,2",
            "1,2",
            "1000001,1,1",
        ] {
            assert!(super::parse_diagnostic_tap(raw).is_err());
        }
    }
}

#[cfg(test)]
mod orientation_override_tests {
    #[test]
    fn explicit_portrait_is_distinct_from_default_and_cli_replay_is_stable() {
        let mut options = super::Options::default();
        assert!(!options.explicit_initial_orientation);
        options.parse_argument("--landscape-right").unwrap();
        options.parse_argument("--portrait").unwrap();
        options.parse_argument("--portrait").unwrap();
        assert!(options.explicit_initial_orientation);
        assert_eq!(
            options.initial_orientation,
            crate::window::DeviceOrientation::Portrait
        );
    }
}
