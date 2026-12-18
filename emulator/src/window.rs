/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Abstraction of window setup, OpenGL context creation and event handling.
//!
//! Implemented using the sdl2 crate (a Rust wrapper for SDL2). All usage of
//! SDL should be confined to this module.
//!
//! There is currently no separation of concerns between a single window and
//! window system interaction in general, because it is assumed only one window
//! will be needed for the runtime of the app.

use crate::gles::present::{present_frame, set_presentation_filter, FrameNotice, UpscaleMode};
use crate::gles::{create_gles1_ctx_no_parent_stack, GLESContext, GLES};
use crate::image::Image;
use crate::matrix::Matrix;
use crate::options::Options;
use crate::Environment;
use sdl2::mouse::MouseButton;
use sdl2::pixels::PixelFormatEnum;
use sdl2::surface::Surface;
use sdl2_sys::SDL_PowerState;
use std::collections::{HashMap, VecDeque};
use std::env;
use std::f32::consts::{FRAC_PI_2, PI};
use std::num::NonZeroU32;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

#[allow(non_camel_case_types)]
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum DeviceFamily {
    iPhone,
    iPad,
}
impl std::fmt::Display for DeviceFamily {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        std::fmt::Debug::fmt(self, f)
    }
}
impl DeviceFamily {
    pub fn portrait_size(&self) -> (u32, u32) {
        match self {
            DeviceFamily::iPhone => (320, 480),
            DeviceFamily::iPad => (768, 1024),
        }
    }
}
impl TryFrom<u64> for DeviceFamily {
    type Error = ();
    fn try_from(value: u64) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(DeviceFamily::iPhone),
            2 => Ok(DeviceFamily::iPad),
            _ => Err(()),
        }
    }
}
impl TryFrom<&str> for DeviceFamily {
    type Error = ();
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "iphone" => Ok(DeviceFamily::iPhone),
            "ipad" => Ok(DeviceFamily::iPad),
            _ => Err(()),
        }
    }
}

#[derive(Copy, Clone, Eq, PartialEq, Debug)]
pub enum DeviceOrientation {
    Portrait,
    PortraitUpsideDown,
    LandscapeLeft,
    LandscapeRight,
}
fn size_for_orientation(
    family: DeviceFamily,
    orientation: DeviceOrientation,
    scale_hack: NonZeroU32,
) -> (u32, u32) {
    let (width, height) = family.portrait_size();
    let scale_hack = scale_hack.get();
    match orientation {
        DeviceOrientation::Portrait => (width * scale_hack, height * scale_hack),
        DeviceOrientation::PortraitUpsideDown => (width * scale_hack, height * scale_hack),
        DeviceOrientation::LandscapeLeft => (height * scale_hack, width * scale_hack),
        DeviceOrientation::LandscapeRight => (height * scale_hack, width * scale_hack),
    }
}
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn window_borders(window: &sdl2::video::Window) -> Result<(u16, u16, u16, u16), String> {
    #[cfg(target_os = "windows")]
    { window.border_size() }
    #[cfg(target_os = "macos")]
    {
        extern "C" { fn hunter_caption_height() -> u16; }
        let _ = window;
        Ok((unsafe { hunter_caption_height() }, 0, 0, 0))
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
fn fit_window_to_work_area(window: &mut sdl2::video::Window, preferred: (u32, u32), center: bool) {
    use sdl2::video::WindowPos::Positioned;
    let bounds = window.display_index().and_then(|i| window.subsystem().display_usable_bounds(i));
    let (work, (top, left, bottom, right)) = match (bounds, window_borders(window)) {
        (Ok(work), Ok(borders)) => (work, borders),
        _ => {
            log!("Could not measure the desktop work area or window frame");
            return;
        }
    };

    // SDL positions the client origin. Leave room on every edge for the
    // native frame, including the caption, inside this monitor's work area.
    let available = (
        work.width().saturating_sub(u32::from(left) + u32::from(right)).max(1),
        work.height().saturating_sub(u32::from(top) + u32::from(bottom)).max(1),
    );
    let size = if preferred.0 <= available.0 && preferred.1 <= available.1 {
        preferred
    } else {
        let ((_, _, w, h), _) = fullscreen_viewport(preferred, available, false);
        (w.max(1), h.max(1))
    };
    let min_x = work.x() + i32::from(left);
    let min_y = work.y() + i32::from(top);
    let spare_x = (available.0 - size.0) as i32;
    let spare_y = (available.1 - size.1) as i32;
    let (x, y) = window.position();
    let position = if center {
        (min_x + spare_x / 2, min_y + spare_y / 2)
    } else {
        (x.clamp(min_x, min_x + spare_x), y.clamp(min_y, min_y + spare_y))
    };
    if window.size() != size {
        if let Err(error) = window.set_size(size.0, size.1) {
            log!("Could not resize the game window: {error}");
            return;
        }
    }
    if window.position() != position {
        window.set_position(Positioned(position.0), Positioned(position.1));
    }
}

/// Fit the oriented backing pixels into the drawable with centered borders.
/// A display smaller than the backing still gets a complete, filtered image.
fn fullscreen_viewport(
    (width, height): (u32, u32),
    (screen_width, screen_height): (u32, u32),
    integer_scaling: bool,
) -> ((u32, u32, u32, u32), bool) {
    let factor = (screen_width / width).min(screen_height / height);
    let nearest = integer_scaling && factor > 0;
    let (scaled_width, scaled_height) = if nearest {
        (width * factor, height * factor)
    } else if u64::from(width) * u64::from(screen_height)
        < u64::from(screen_width) * u64::from(height)
    {
        (
            (f64::from(screen_height) * f64::from(width) / f64::from(height)).round() as u32,
            screen_height,
        )
    } else {
        (
            screen_width,
            (f64::from(screen_width) * f64::from(height) / f64::from(width)).round() as u32,
        )
    };
    (
        (
            (screen_width - scaled_width) / 2,
            (screen_height - scaled_height) / 2,
            scaled_width,
            scaled_height,
        ),
        nearest,
    )
}

#[cfg(test)]
mod viewport_tests {
    use super::fullscreen_viewport;

    #[test]
    fn ipad_output_fits_1440p_without_distorting() {
        let screen = (2560, 1440);
        let backing = (1024, 768);
        assert_eq!(
            fullscreen_viewport(backing, screen, false),
            ((320, 0, 1920, 1440), false)
        );
        assert_eq!(
            fullscreen_viewport(backing, screen, true),
            ((768, 336, 1024, 768), true)
        );
    }

    #[test]
    fn integer_scale_counts_backing_pixels_and_uses_the_largest_factor_that_fits() {
        assert_eq!(
            fullscreen_viewport((480, 320), (2560, 1440), true),
            ((320, 80, 1920, 1280), true)
        );
        assert_eq!(
            fullscreen_viewport((960, 640), (2400, 1080), true),
            ((720, 220, 960, 640), true)
        );
        assert_eq!(
            fullscreen_viewport((1024, 768), (3840, 2160), true),
            ((896, 312, 2048, 1536), true)
        );
    }

    #[test]
    fn integer_scale_falls_back_to_fit_when_the_backing_is_too_large() {
        assert_eq!(
            fullscreen_viewport((1024, 768), (1280, 720), true),
            ((160, 0, 960, 720), false)
        );
    }
}

fn rotate_fullscreen_size(orientation: DeviceOrientation, screen_size: (u32, u32)) -> (u32, u32) {
    let (short_side, long_side) = if screen_size.0 < screen_size.1 {
        (screen_size.0, screen_size.1)
    } else {
        (screen_size.1, screen_size.0)
    };
    match orientation {
        DeviceOrientation::Portrait | DeviceOrientation::PortraitUpsideDown => {
            (short_side, long_side)
        }
        DeviceOrientation::LandscapeLeft | DeviceOrientation::LandscapeRight => {
            (long_side, short_side)
        }
    }
}
/// Tell SDL2 what orientation we want. Only useful on Android.
fn set_sdl2_orientation(orientation: DeviceOrientation) {
    // Despite the name, this hint works on Android too.
    sdl2::hint::set(
        "SDL_IOS_ORIENTATIONS",
        match orientation {
            DeviceOrientation::Portrait => "Portrait",
            // The inversion is deliberate. These probably correspond to
            // iPhone OS content orientations?
            DeviceOrientation::PortraitUpsideDown => "PortraitUpsideDown",
            DeviceOrientation::LandscapeLeft => "LandscapeRight",
            DeviceOrientation::LandscapeRight => "LandscapeLeft",
        },
    );
}

#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum FingerId {
    Diagnostic,
    Mouse,
    Touch(i64),
    VirtualCursor,
    ButtonToTouch(crate::options::Button),
    StickToTouch,
    DpadToTouch,
}
pub type Coords = (f32, f32);

#[derive(Default)]
struct DpadState {
    left: bool,
    right: bool,
    up: bool,
    down: bool,
    active: bool,
}

#[derive(Debug)]
pub enum TextInputEvent {
    Text(String),
    Backspace,
    Return,
}

#[derive(Debug)]
pub enum Event {
    /// User requested quit.
    Quit,
    /// OS has informed touchHLE it will soon become inactive.
    /// (iOS `applicationWillResignActive:`, Android `onPause()`)
    AppWillResignActive,
    /// OS has informed touchHLE it will soon terminate.
    /// (iOS `applicationWillTerminate:`, Android `onDestroy()`)
    AppWillTerminate,
    TouchesDown(HashMap<FingerId, Coords>),
    TouchesMove(HashMap<FingerId, Coords>),
    TouchesUp(HashMap<FingerId, Coords>),
    /// User pressed F12, requesting that execution be paused and the debugger
    /// take over.
    EnterDebugger,
    TextInput(TextInputEvent),
}

#[cfg(any(target_os = "android", test))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AndroidResume {
    Foreground,
    Terminating,
    GraphicsReset,
}

#[cfg(any(target_os = "android", test))]
fn wait_for_android_foreground(
    mut next_event: impl FnMut() -> sdl2::event::Event,
    has_pending: impl Fn(sdl2::event::EventType) -> bool,
) -> AndroidResume {
    use sdl2::event::{Event, EventType};

    loop {
        match next_event() {
            Event::Quit { .. } | Event::AppTerminating { .. } => return AndroidResume::Terminating,
            Event::RenderDeviceReset { .. } => return AndroidResume::GraphicsReset,
            Event::AppDidEnterForeground { .. } => {
                // SDL queues the foreground and reset events in the same pump
                // cycle if it has to replace the EGL context.
                if has_pending(EventType::Quit) || has_pending(EventType::AppTerminating) {
                    return AndroidResume::Terminating;
                }
                if has_pending(EventType::RenderDeviceReset) {
                    return AndroidResume::GraphicsReset;
                }
                return AndroidResume::Foreground;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod android_resume_tests {
    use super::{wait_for_android_foreground, AndroidResume};
    use sdl2::event::{Event, EventType};

    #[test]
    fn two_background_cycles_wait_until_did_enter_foreground() {
        let cycle = || {
            [
                Event::AppDidEnterBackground { timestamp: 0 },
                Event::AppWillEnterForeground { timestamp: 0 },
                Event::AppDidEnterForeground { timestamp: 0 },
            ]
        };
        let mut events = cycle().into_iter().chain(cycle());
        for _ in 0..2 {
            assert_eq!(
                wait_for_android_foreground(|| events.next().unwrap(), |_| false),
                AndroidResume::Foreground
            );
        }
        assert!(events.next().is_none());
    }

    #[test]
    fn activity_destruction_or_egl_reset_takes_precedence_over_foreground() {
        for event in [
            Event::Quit { timestamp: 0 },
            Event::AppTerminating { timestamp: 0 },
        ] {
            assert_eq!(
                wait_for_android_foreground(|| event.clone(), |_| false),
                AndroidResume::Terminating
            );
        }
        for (pending, expected) in [
            (EventType::AppTerminating, AndroidResume::Terminating),
            (EventType::RenderDeviceReset, AndroidResume::GraphicsReset),
        ] {
            assert_eq!(
                wait_for_android_foreground(
                    || Event::AppDidEnterForeground { timestamp: 0 },
                    |kind| kind == pending
                ),
                expected
            );
        }
    }
}

pub enum BatteryState {
    Unknown,
    OnBattery,
    NoBattery,
    Charging,
    Full,
}

pub enum GLVersion {
    /// OpenGL ES 1.1
    GLES11,
    /// Native Android shader context, including guest GLES2 compatibility.
    GLES30,
    /// OpenGL 2.1 compatibility profile
    GL21Compat,
}

pub struct GLContext(sdl2::video::GLContext);

impl GLContext {
    pub fn is_current(&self) -> bool {
        self.0.is_current()
    }
}

fn surface_from_image(image: &Image) -> Surface<'_> {
    let src_pixels = image.pixels();
    let (width, height) = image.dimensions();

    let mut surface = Surface::new(width, height, PixelFormatEnum::RGBA32).unwrap();
    let (width, height) = (width as usize, height as usize);
    let pitch = surface.pitch() as usize;
    surface.with_lock_mut(|dst_pixels| {
        for y in 0..height {
            for x in 0..width {
                for channel in 0..4 {
                    let src_idx = y * width * 4 + x * 4 + channel;
                    let dst_idx = y * pitch + x * 4 + channel;
                    dst_pixels[dst_idx] = src_pixels[src_idx];
                }
            }
        }
    });
    surface
}

pub struct Window {
    _sdl_ctx: sdl2::Sdl,
    video_ctx: sdl2::VideoSubsystem,
    window: sdl2::video::Window,
    event_pump: sdl2::EventPump,
    event_queue: VecDeque<Event>,
    last_polled: Instant,
    /// Separate queue for extremely high-priority events (e.g. app about to
    /// terminate).
    high_priority_event: Option<Event>,
    enable_event_polling: bool,
    #[cfg(target_os = "android")]
    pub(crate) android_suspended_time: Duration,
    #[cfg(target_os = "macos")]
    max_height: u32,
    #[cfg(target_os = "macos")]
    viewport_y_offset: u32,
    /// Current desktop window mode. Mobile always uses full screen.
    fullscreen: bool,
    integer_scaling: bool,
    pub(crate) upscale: UpscaleMode,
    notice: Option<(Instant, FrameNotice)>,
    pub(crate) game_clock: crate::game_clock::GameClock,
    editing_text: std::cell::Cell<bool>,
    backing_scale: u32,
    scale_hack: NonZeroU32,
    internal_gl_ins: Option<Box<dyn GLESContext>>,
    #[cfg(target_os = "android")]
    pub(crate) composite_filter: Option<crate::gles::android_composite::CompositeFilter>,
    splash_image: Option<Image>,
    device_family: DeviceFamily,
    device_orientation: DeviceOrientation,
    controller_ctx: sdl2::GameControllerSubsystem,
    controllers: Vec<sdl2::controller::GameController>,
    dpad_state: DpadState,
    stick_active: bool,
    _sensor_ctx: sdl2::SensorSubsystem,
    accelerometer: Option<sdl2::sensor::Sensor>,
    virtual_cursor_last: Option<(f32, f32, bool, bool)>,
    virtual_cursor_last_unsticky: Option<(f32, f32, Instant)>,
    virtual_accelerometer_last: Option<(f32, f32, bool)>,
    /// Whether or not we are on the "main" environment stack (rather than
    /// a coroutine stack). Checked in various functions to make sure that
    /// certain SDL functions (that call JNI functions) are on the main
    /// stack on Android.
    pub(super) on_main_stack: bool,
}

fn speed_key(key: sdl2::keyboard::Keycode, modifiers: sdl2::keyboard::Mod) -> Option<bool> {
    use sdl2::keyboard::{Keycode, Mod};
    if !(modifiers - (Mod::NUMMOD | Mod::CAPSMOD)).is_empty() {
        return None;
    }
    match key {
        Keycode::Num1 | Keycode::Kp1 => Some(false),
        Keycode::Num2 | Keycode::Kp2 => Some(true),
        _ => None,
    }
}

impl Window {
    /// Returns [true] if touchHLE is running on a device where we should always
    /// display fullscreen, but SDL2 will let us control the orientation, i.e.
    /// Android devices.
    pub fn rotatable_fullscreen() -> bool {
        env::consts::OS == "android"
    }
    pub fn new(
        title: &str,
        icon: Option<Image>,
        launch_image: Option<Image>,
        options: &Options,
    ) -> Window {
        // Use physical pixels. Otherwise Windows can magnify a correctly
        // integer-scaled OpenGL frame again at 125% or 150% display scaling.
        #[cfg(target_os = "windows")]
        sdl2::hint::set("SDL_WINDOWS_DPI_AWARENESS", "permonitorv2");
        // SDL reads this when the video subsystem starts. It detaches the
        // surface and waits on Android's resume semaphore in our pause loop.
        #[cfg(target_os = "android")]
        sdl2::hint::set("SDL_ANDROID_BLOCK_ON_PAUSE", "1");
        let sdl_ctx = sdl2::init().unwrap();
        let video_ctx = sdl_ctx.video().unwrap();

        // The "hidapi" feature of rust-sdl2 is enabled so that sdl2::sensor
        // is available, but we don't want to enable SDL's HIDAPI controller
        // drivers because they cause duplicated controllers on macOS
        // (https://github.com/libsdl-org/SDL/issues/7479). Once that's fixed,
        // remove this (https://github.com/touchHLE/touchHLE/issues/85).
        sdl2::hint::set("SDL_JOYSTICK_HIDAPI", "0");

        if env::consts::OS == "android" {
            // It's important to set context version BEFORE window creation
            // ref. https://wiki.libsdl.org/SDL2/SDL_GLattr
            let attr = video_ctx.gl_attr();
            attr.set_context_version(1, 1);
            attr.set_context_profile(sdl2::video::GLProfile::GLES);
        }

        // Separate mouse and touch events
        sdl2::hint::set("SDL_TOUCH_MOUSE_EVENTS", "0");

        // SDL2 disables the screen saver by default, but iPhone OS enables
        // the idle timer that triggers sleep by default, so we turn it back on
        // here, and then the app can disable it if it wants to.
        video_ctx.enable_screen_saver();

        let scale_hack = options.scale_hack;
        // TODO: some apps specify their orientation in Info.plist, we could use
        // that here.
        let device_family = options.device_family.unwrap_or(DeviceFamily::iPhone);
        let device_orientation = options.initial_orientation;
        let fullscreen = options.fullscreen;

        let mut window = if Self::rotatable_fullscreen() {
            // Without this, SDL will force fullscreen mode to be portrait.
            set_sdl2_orientation(device_orientation);
            let screen_size = video_ctx.display_bounds(0).unwrap().size();
            let (width, height) = rotate_fullscreen_size(device_orientation, screen_size);
            let window = video_ctx
                .window(title, width, height)
                .fullscreen()
                .opengl()
                .build()
                .unwrap();
            window
        } else {
            let (width, height) =
                size_for_orientation(device_family, device_orientation, scale_hack);
            let mut builder = video_ctx.window(title, width, height);
            builder.position_centered().opengl();
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            if !fullscreen {
                builder.hidden();
            }
            #[cfg(target_os = "macos")]
            builder.allow_highdpi();
            if fullscreen {
                builder.fullscreen_desktop();
            }
            builder.build().unwrap()
        };

        #[cfg(any(target_os = "windows", target_os = "macos"))]
        if !fullscreen {
            let preferred = size_for_orientation(device_family, device_orientation, scale_hack);
            fit_window_to_work_area(&mut window, preferred, true);
            window.show();
        }

        if env::consts::OS == "android" {
            // Sanity check
            let gl_attr = video_ctx.gl_attr();
            debug_assert_eq!(gl_attr.context_profile(), sdl2::video::GLProfile::GLES);
            debug_assert_eq!(gl_attr.context_version(), (1, 1));
        }

        if let Some(icon) = icon {
            window.set_icon(surface_from_image(&icon));
        }

        let event_pump = sdl_ctx.event_pump().unwrap();

        let controller_ctx = sdl_ctx.game_controller().unwrap();

        let sensor_ctx = sdl_ctx.sensor().unwrap();
        let mut accelerometer: Option<sdl2::sensor::Sensor> = None;
        if let Ok(num_sensors) = sensor_ctx.num_sensors() {
            for sensor_idx in 0..num_sensors {
                if let Ok(sensor) = sensor_ctx.open(sensor_idx) {
                    if sensor.sensor_type() == sdl2::sensor::SensorType::Accelerometer {
                        log!("Accelerometer detected: {}.", sensor.name());
                        accelerometer = Some(sensor);
                        break;
                    }
                }
            }
        }

        #[cfg(target_os = "macos")]
        let max_height = window.size().1;

        let mut window = Window {
            _sdl_ctx: sdl_ctx,
            video_ctx,
            window,
            event_pump,
            event_queue: VecDeque::new(),
            last_polled: Instant::now() - Duration::from_secs(1),
            high_priority_event: None,
            enable_event_polling: true,
            #[cfg(target_os = "android")]
            android_suspended_time: Duration::ZERO,
            #[cfg(target_os = "macos")]
            max_height,
            #[cfg(target_os = "macos")]
            viewport_y_offset: 0,
            fullscreen,
            integer_scaling: options.integer_scaling,
            upscale: options.upscale,
            notice: None,
            game_clock: crate::game_clock::GameClock::new(Instant::now()),
            editing_text: std::cell::Cell::new(false),
            backing_scale: if options.experimental_retina { 2 } else { 1 },
            scale_hack,
            internal_gl_ins: None,
            #[cfg(target_os = "android")]
            composite_filter: None,
            splash_image: launch_image,
            device_family,
            device_orientation,
            controller_ctx,
            controllers: Vec::new(),
            dpad_state: DpadState::default(),
            stick_active: false,
            _sensor_ctx: sensor_ctx,
            accelerometer,
            virtual_cursor_last: None,
            virtual_cursor_last_unsticky: None,
            virtual_accelerometer_last: None,
            on_main_stack: true,
        };

        // Set up OpenGL ES context used for splash screen and app UI rendering
        // (see src/frameworks/core_animation/composition.rs). OpenGL ES is used
        // because SDL2 won't let us use more than one graphics API in the same
        // window, and we also need OpenGL ES for the app's own rendering.
        let mut gl_ins = create_gles1_ctx_no_parent_stack(&mut window, options);
        {
            let gl_ctx = gl_ins.make_current(&mut window);
            log!("Driver info: {}", unsafe { gl_ctx.driver_description() });
        }
        window.internal_gl_ins = Some(gl_ins);
        #[cfg(target_os = "android")]
        if options.upscale == UpscaleMode::Anime4K {
            match crate::gles::android_composite::CompositeFilter::new(&window) {
                Ok(filter) => window.composite_filter = Some(filter),
                Err(error) => { log!("Android compositor filter unavailable: {error}"); }
            }
            drop(window.make_internal_gl_ctx_current());
        }

        if window.splash_image.is_some() {
            window.display_splash();
        }

        window
    }

    /// Poll for events from the OS. This needs to be done reasonably often
    /// (60Hz is probably fine) so that the host OS doesn't consider touchHLE
    /// to be unresponsive. Note that events are not returned by this function,
    /// since we often need to defer actually handling them.
    ///
    /// Since polling can be quite expensive, this function will skip it if it
    /// was called too recently.
    pub fn poll_for_events(&mut self, options: &Options) {
        assert!(self.on_main_stack);
        let now = Instant::now();
        // poll roughly twice per frame to try to avoid missing frames sometimes
        if now.duration_since(self.last_polled) < Duration::from_secs_f64(1.0 / 120.0) {
            return;
        }
        self.last_polled = now;

        fn transform_input_coords(
            window: &Window,
            (in_x, in_y): (f32, f32),
            independent_of_viewport: bool,
        ) -> (f32, f32) {
            let (vx, vy, vw, vh) = if independent_of_viewport {
                let (width, height) = size_for_orientation(
                    window.device_family,
                    window.device_orientation,
                    NonZeroU32::new(1).unwrap(),
                );
                (0, 0, width, height)
            } else {
                window.viewport()
            };
            // normalize to unit square centred on origin
            let x = (in_x - vx as f32) / vw as f32 - 0.5;
            let y = (in_y - vy as f32) / vh as f32 - 0.5;
            // rotate
            let matrix = window.rotation_matrix().inverse().unwrap();
            let [x, y] = matrix.transform([x, y]);
            // back to pixels
            let (out_w, out_h) = window.size_unrotated_unscaled();
            let out_x = (x + 0.5) * out_w as f32;
            let out_y = (y + 0.5) * out_h as f32;
            // Round to match touch precision of official devices.
            (out_x.round(), out_y.round())
        }
        fn transform_virt_accel_coords(window: &Window, (in_x, in_y): Coords) -> Coords {
            let (_, _, vw, vh) = window.viewport();
            let out_x = ((in_x / vw as f32) * 2.0 - 1.0).clamp(-1.0, 1.0);
            let out_y = ((in_y / vh as f32) * 2.0 - 1.0).clamp(-1.0, 1.0);
            (out_x, out_y)
        }
        fn translate_button(button: sdl2::controller::Button) -> Option<crate::options::Button> {
            match button {
                sdl2::controller::Button::DPadLeft => Some(crate::options::Button::DPadLeft),
                sdl2::controller::Button::DPadUp => Some(crate::options::Button::DPadUp),
                sdl2::controller::Button::DPadRight => Some(crate::options::Button::DPadRight),
                sdl2::controller::Button::DPadDown => Some(crate::options::Button::DPadDown),
                sdl2::controller::Button::Start => Some(crate::options::Button::Start),
                sdl2::controller::Button::A => Some(crate::options::Button::A),
                sdl2::controller::Button::B => Some(crate::options::Button::B),
                sdl2::controller::Button::X => Some(crate::options::Button::X),
                sdl2::controller::Button::Y => Some(crate::options::Button::Y),
                sdl2::controller::Button::LeftShoulder => {
                    Some(crate::options::Button::LeftShoulder)
                }
                _ => None,
            }
        }
        fn finger_absolute_coords(window: &Window, (x, y): (f32, f32)) -> (f32, f32) {
            let (screen_width, screen_height) = window.window.drawable_size();
            (screen_width as f32 * x, screen_height as f32 * y)
        }
        fn mouse_absolute_coords(window: &Window, x: i32, y: i32) -> Coords {
            // SDL reports mouse coordinates in window units. Presentation
            // uses framebuffer pixels, which can differ on HiDPI.
            let (width, height) = window.window.size();
            let (drawable_width, drawable_height) = window.window.drawable_size();
            (
                x as f32 * drawable_width as f32 / width.max(1) as f32,
                y as f32 * drawable_height as f32 / height.max(1) as f32,
            )
        }

        let mut controller_updated = false;
        // event_pump doesn't have a method to peek on events
        // so, we keep track of an unconsumed one from a previous loop iteration
        // FIXME: use peek_event() from even_subsystem
        let mut previous_event: Option<sdl2::event::Event> = None;
        while self.enable_event_polling {
            use sdl2::event::Event as E;
            let event = if let Some(e) = previous_event.take() {
                match e {
                    E::Unknown { .. } => (),
                    _ => log_dbg!("Consuming previous event: {:?}", e),
                }
                e
            } else if let Some(e) = self.event_pump.poll_event() {
                match e {
                    E::Unknown { .. } => (),
                    _ => log_dbg!("Consuming new event: {:?}", e),
                }
                e
            } else {
                break;
            };

            if let E::KeyDown { keycode: Some(key), keymod, repeat: false, .. } = event {
                if let Some(faster) = speed_key(key, keymod).filter(|_| !self.editing_text.get()) {
                    let now = Instant::now();
                    let quarters = self.game_clock.step(now, faster);
                    self.notice = Some((now + Duration::from_secs(2), FrameNotice::Speed(quarters)));
                    let label = format!("{:.2}x", f64::from(quarters) / 4.0);
                    log!("Game speed: {label}");
                    #[cfg(target_os = "android")]
                    {
                        // The Android GLES presenter bypasses desktop notices.
                        extern "C" {
                            fn SDL_AndroidShowToast(message: *const std::ffi::c_char,
                                duration: i32, gravity: i32, x: i32, y: i32) -> i32;
                        }
                        let message = std::ffi::CString::new(label).unwrap();
                        unsafe { SDL_AndroidShowToast(message.as_ptr(), 0, -1, 0, 0); }
                    }
                    continue;
                }
            }

            // Virtual accelerometer
            match event {
                E::MouseButtonDown {
                    x,
                    y,
                    mouse_btn: MouseButton::Right,
                    ..
                } => {
                    let (x, y) =
                        transform_virt_accel_coords(self, mouse_absolute_coords(self, x, y));
                    self.virtual_accelerometer_last = Some((x, y, true));
                }
                E::MouseMotion {
                    x, y, mousestate, ..
                } if mousestate.right() => {
                    let (x, y) =
                        transform_virt_accel_coords(self, mouse_absolute_coords(self, x, y));
                    self.virtual_accelerometer_last = Some((x, y, true));
                }
                E::MouseButtonUp {
                    x,
                    y,
                    mouse_btn: MouseButton::Right,
                    ..
                } => {
                    let (x, y) =
                        transform_virt_accel_coords(self, mouse_absolute_coords(self, x, y));
                    self.virtual_accelerometer_last = Some((x, y, false));
                }
                _ => {}
            }

            self.event_queue.push_back(match event {
                #[cfg(target_os = "android")]
                E::Quit { .. } => {
                    self.high_priority_event = Some(Event::Quit);
                    self.enable_event_polling = false;
                    return;
                }
                #[cfg(not(target_os = "android"))]
                E::Quit { .. } => Event::Quit,
                E::MouseButtonDown {
                    x,
                    y,
                    mouse_btn: MouseButton::Left,
                    ..
                } => {
                    let coords =
                        transform_input_coords(self, mouse_absolute_coords(self, x, y), false);
                    log_dbg!("MouseButtonDown x {}, y {}, coords {:?}", x, y, coords);
                    Event::TouchesDown(HashMap::from([(FingerId::Mouse, coords)]))
                }
                E::MouseMotion {
                    x, y, mousestate, ..
                } if mousestate.left() => {
                    let coords =
                        transform_input_coords(self, mouse_absolute_coords(self, x, y), false);
                    log_dbg!("MouseMotion x {}, y {}, coords {:?}", x, y, coords);
                    Event::TouchesMove(HashMap::from([(FingerId::Mouse, coords)]))
                }
                E::MouseButtonUp {
                    x,
                    y,
                    mouse_btn: MouseButton::Left,
                    ..
                } => {
                    let coords =
                        transform_input_coords(self, mouse_absolute_coords(self, x, y), false);
                    log_dbg!("MouseButtonUp x {}, y {}, coords {:?}", x, y, coords);
                    Event::TouchesUp(HashMap::from([(FingerId::Mouse, coords)]))
                }
                E::ControllerDeviceAdded { which, .. } => {
                    self.controller_added(which);
                    continue;
                }
                E::ControllerDeviceRemoved { which, .. } => {
                    self.controller_removed(which);
                    continue;
                }
                // Note that accelerometer simulation with analog sticks is
                // handled with polling, rather than being event-based.
                E::ControllerButtonUp { button, .. } | E::ControllerButtonDown { button, .. } => {
                    controller_updated = true;
                    let Some(button) = translate_button(button) else {
                        continue;
                    };
                    // Called whenever a DPad direction is pressed or released
                    if (button == crate::options::Button::DPadLeft
                        || button == crate::options::Button::DPadUp
                        || button == crate::options::Button::DPadRight
                        || button == crate::options::Button::DPadDown)
                        && options.dpad_to_touch.is_some()
                    {
                        let Some((x, y, w, h)) = options.dpad_to_touch else {
                            unreachable!();
                        };

                        // Update held state
                        let pressed = matches!(event, E::ControllerButtonDown { .. });
                        match button {
                            crate::options::Button::DPadLeft => self.dpad_state.left = pressed,
                            crate::options::Button::DPadRight => self.dpad_state.right = pressed,
                            crate::options::Button::DPadUp => self.dpad_state.up = pressed,
                            crate::options::Button::DPadDown => self.dpad_state.down = pressed,
                            _ => unreachable!(),
                        }

                        // Compute center
                        let cx = x + w * 0.5;
                        let cy = y + h * 0.5;

                        // Compute combined delta
                        let mut dx = 0.0;
                        let mut dy = 0.0;

                        if self.dpad_state.left {
                            dx -= 0.5 * w;
                        }
                        if self.dpad_state.right {
                            dx += 0.5 * w;
                        }
                        if self.dpad_state.up {
                            dy -= 0.5 * h;
                        }
                        if self.dpad_state.down {
                            dy += 0.5 * h;
                        }

                        // Final coords: center + movement
                        let coords = transform_input_coords(self, (cx + dx, cy + dy), true);

                        // Send TouchDown if any dpad is held, TouchUp if none
                        let any_held = self.dpad_state.left
                            || self.dpad_state.right
                            || self.dpad_state.up
                            || self.dpad_state.down;

                        if !self.dpad_state.active && any_held {
                            // New touch
                            self.dpad_state.active = true;
                            Event::TouchesDown(HashMap::from([(FingerId::DpadToTouch, coords)]))
                        } else if self.dpad_state.active && any_held {
                            // Move existing touch
                            Event::TouchesMove(HashMap::from([(FingerId::DpadToTouch, coords)]))
                        } else if self.dpad_state.active && !any_held {
                            // Release touch
                            self.dpad_state.active = false;
                            Event::TouchesUp(HashMap::from([(FingerId::DpadToTouch, coords)]))
                        } else {
                            continue;
                        }
                    } else {
                        let Some(&(x, y)) = options.button_to_touch.get(&button) else {
                            continue;
                        };
                        match event {
                            E::ControllerButtonUp { .. } => {
                                let coords = transform_input_coords(self, (x, y), true);
                                Event::TouchesUp(HashMap::from([(
                                    FingerId::ButtonToTouch(button),
                                    coords,
                                )]))
                            }
                            E::ControllerButtonDown { .. } => {
                                let coords = transform_input_coords(self, (x, y), true);
                                Event::TouchesDown(HashMap::from([(
                                    FingerId::ButtonToTouch(button),
                                    coords,
                                )]))
                            }
                            _ => unreachable!(),
                        }
                    }
                }
                E::ControllerAxisMotion { axis, .. } => {
                    controller_updated = true;
                    let Some((x, y, w, h)) = options.stick_to_touch else {
                        continue;
                    };
                    if axis == sdl2::controller::Axis::LeftX
                        || axis == sdl2::controller::Axis::LeftY
                    {
                        let (stick_x, stick_y, _) = self.get_controller_stick(options, true);
                        let coords = transform_input_coords(
                            self,
                            (
                                x + ((stick_x + 1.0) / 2.0) * w,
                                y + ((stick_y + 1.0) / 2.0) * h,
                            ),
                            true,
                        );
                        if stick_x.abs() < options.deadzone && stick_y.abs() < options.deadzone {
                            if !self.stick_active {
                                // Ignore deadzone events when stick is inactive
                                continue;
                            } else {
                                // Release touch when stick returns to deadzone
                                self.stick_active = false;
                                Event::TouchesUp(HashMap::from([(FingerId::StickToTouch, coords)]))
                            }
                        } else if !self.stick_active {
                            // New touch
                            self.stick_active = true;
                            Event::TouchesDown(HashMap::from([(FingerId::StickToTouch, coords)]))
                        } else {
                            // Move existing touch
                            Event::TouchesMove(HashMap::from([(FingerId::StickToTouch, coords)]))
                        }
                    } else {
                        continue;
                    }
                }
                #[cfg(any(target_os = "windows", target_os = "macos"))]
                E::Window { win_event: sdl2::event::WindowEvent::DisplayChanged(_), .. }
                    if !self.fullscreen => {
                    let preferred = size_for_orientation(self.device_family, self.device_orientation, self.scale_hack);
                    fit_window_to_work_area(&mut self.window, preferred, false);
                    continue;
                }
                E::AppWillEnterBackground { .. } => {
                    log!("Received app-will-resign-active event.");
                    assert!(self.high_priority_event.is_none());
                    self.high_priority_event = Some(Event::AppWillResignActive);
                    // The guest must see this before another SDL pump can wait
                    // for the foreground. UIKit will cancel active touches.
                    self.enable_event_polling = false;
                    #[cfg(target_os = "android")]
                    {
                        self.event_queue.clear();
                        self.dpad_state = DpadState::default();
                        self.stick_active = false;
                        self.virtual_cursor_last = None;
                        self.virtual_cursor_last_unsticky = None;
                        self.virtual_accelerometer_last = None;
                        return;
                    }
                    #[cfg(not(target_os = "android"))]
                    continue;
                }
                E::AppTerminating { .. } => {
                    log!("Received app-will-terminate event.");
                    assert!(self.high_priority_event.is_none());
                    self.high_priority_event = Some(Event::AppWillTerminate);
                    self.enable_event_polling = false;
                    continue;
                }
                E::FingerUp {
                    timestamp,
                    finger_id,
                    x,
                    y,
                    ..
                }
                | E::FingerMotion {
                    timestamp,
                    finger_id,
                    x,
                    y,
                    ..
                }
                | E::FingerDown {
                    timestamp,
                    finger_id,
                    x,
                    y,
                    ..
                } => {
                    log_dbg!("Starting multi-touch for {:?}", event);
                    // To implement multi-touch we accumulate here same touch
                    // events at the same timestamp. This is consistent with
                    // UIKit, but could be broken if events come out of order.
                    // (in worst case we separate multi-touches in several ones)
                    // TODO: handle out of order touches
                    let curr_timestamp = timestamp;
                    let abs_coords = finger_absolute_coords(self, (x, y));
                    let coords = transform_input_coords(self, abs_coords, false);
                    log_dbg!("Finger event x {}, y {}, coords {:?}", x, y, coords);
                    let mut map = HashMap::from([(FingerId::Touch(finger_id), coords)]);
                    while let Some(next) = self.event_pump.poll_event() {
                        match next {
                            E::Unknown { .. } => (),
                            _ => log_dbg!("Next possible multi-touch event: {:?}", next),
                        }
                        match next {
                            E::FingerUp {
                                timestamp,
                                finger_id,
                                x,
                                y,
                                ..
                            }
                            | E::FingerMotion {
                                timestamp,
                                finger_id,
                                x,
                                y,
                                ..
                            }
                            | E::FingerDown {
                                timestamp,
                                finger_id,
                                x,
                                y,
                                ..
                            } if timestamp == curr_timestamp && next.is_same_kind_as(&event) => {
                                let abs_coords = finger_absolute_coords(self, (x, y));
                                let coords = transform_input_coords(self, abs_coords, false);
                                map.insert(FingerId::Touch(finger_id), coords);
                            }
                            E::MultiGesture { timestamp, .. } if timestamp == curr_timestamp => {
                                // TODO: handle gestures
                                continue;
                            }
                            _ => {
                                // event_pump doesn't have a method to peek on
                                // events, so we keep track of an unconsumed
                                // one from a previous loop iteration
                                assert!(previous_event.is_none());
                                previous_event = Some(next);
                                break;
                            }
                        }
                    }
                    log_dbg!("Finishing multi-touch for {:?} with {:?}", event, map);
                    match event {
                        E::FingerUp { .. } => Event::TouchesUp(map),
                        E::FingerMotion { .. } => Event::TouchesMove(map),
                        E::FingerDown { .. } => Event::TouchesDown(map),
                        _ => unreachable!(),
                    }
                }
                E::KeyDown {
                    keycode: Some(sdl2::keyboard::Keycode::F11),
                    repeat: false,
                    ..
                } if !Self::rotatable_fullscreen() => {
                    self.toggle_fullscreen();
                    continue;
                }
                #[cfg(not(target_os = "android"))]
                E::KeyDown {
                    keycode: Some(sdl2::keyboard::Keycode::F9),
                    repeat: false,
                    ..
                } if !Self::rotatable_fullscreen() => {
                    // The fit filter is invisible at 1:1 and is bypassed by
                    // integer scaling. Enter a mode where F9 can be compared.
                    if !self.fullscreen || self.integer_scaling {
                        self.integer_scaling = false;
                        self.upscale = UpscaleMode::Anime4K;
                        if !self.fullscreen {
                            self.toggle_fullscreen();
                        }
                    } else {
                        self.upscale = self.upscale.next();
                    }
                    self.notice = Some((Instant::now() + Duration::from_secs(2), FrameNotice::Filter));
                    log!("Upscaling filter: {}", self.upscale.label());
                    continue;
                }
                E::KeyDown {
                    keycode: Some(sdl2::keyboard::Keycode::F10),
                    repeat: false,
                    ..
                } => {
                    self.integer_scaling = !self.integer_scaling;
                    let mode = if self.integer_scaling {
                        "integer"
                    } else {
                        "fit"
                    };
                    log!("Fullscreen scaling mode: {mode}");
                    continue;
                }
                E::KeyDown {
                    keycode: Some(sdl2::keyboard::Keycode::F12),
                    ..
                } => {
                    // Log this so you can tell when touchHLE has received
                    // the event but it's stuck in the queue.
                    echo!("F12 pressed, EnterDebugger event queued.");
                    Event::EnterDebugger
                }
                E::KeyDown {
                    keycode: Some(sdl2::keyboard::Keycode::Backspace),
                    ..
                } => {
                    log_dbg!("SDL TextInput Backspace");
                    Event::TextInput(TextInputEvent::Backspace)
                }
                E::KeyDown {
                    keycode: Some(sdl2::keyboard::Keycode::Return),
                    ..
                } => {
                    log_dbg!("SDL TextInput Return");
                    Event::TextInput(TextInputEvent::Return)
                }
                E::TextInput { text, .. } => {
                    log_dbg!("SDL TextInput {}", text);
                    Event::TextInput(TextInputEvent::Text(text))
                }
                _ => continue,
            })
        }

        if controller_updated {
            let (new_x, new_y, pressed, pressed_changed, moved) =
                self.update_virtual_cursor(options);
            self.event_queue
                .push_back(match (pressed, pressed_changed, moved) {
                    (true, true, _) => {
                        let coords = transform_input_coords(self, (new_x, new_y), false);
                        Event::TouchesDown(HashMap::from([(FingerId::VirtualCursor, coords)]))
                    }
                    (false, true, _) => {
                        let coords = transform_input_coords(self, (new_x, new_y), false);
                        Event::TouchesUp(HashMap::from([(FingerId::VirtualCursor, coords)]))
                    }
                    (true, _, true) => {
                        let coords = transform_input_coords(self, (new_x, new_y), false);
                        Event::TouchesMove(HashMap::from([(FingerId::VirtualCursor, coords)]))
                    }
                    _ => return,
                });
        }
    }

    /// Enqueue explicit guest integration-test input through the normal event
    /// path. This does not send mouse or keyboard input to Windows.
    pub(crate) fn queue_diagnostic_touch(&mut self, down: bool, coords: Coords) {
        let (width, height) = self.size_unrotated_unscaled();
        assert!(
            coords.0 >= 0.0
                && coords.0 < width as f32
                && coords.1 >= 0.0
                && coords.1 < height as f32,
            "Diagnostic tap is outside device bounds"
        );
        let points = HashMap::from([(FingerId::Diagnostic, coords)]);
        self.event_queue.push_back(if down {
            Event::TouchesDown(points)
        } else {
            Event::TouchesUp(points)
        });
    }

    /// Guest keyboard counterpart of queue_diagnostic_touch; explicit test opt-in.
    pub(crate) fn queue_diagnostic_text(&mut self, event: TextInputEvent) {
        self.event_queue.push_back(Event::TextInput(event));
    }

    /// Pop an event from the queue (in FIFO order, except for high priority
    /// events)
    pub fn pop_event(&mut self) -> Option<Event> {
        self.high_priority_event
            .take()
            .or_else(|| self.event_queue.pop_front())
    }

    #[cfg(target_os = "android")]
    pub(crate) fn wait_for_android_resume(&mut self) -> AndroidResume {
        assert!(self.on_main_stack && !self.enable_event_polling);
        let started = Instant::now();
        let resume = wait_for_android_foreground(
            || {
                use sdl2::event::Event;
                let event = self.event_pump.wait_event();
                match event {
                    Event::ControllerDeviceAdded { which, .. } => self.controller_added(which),
                    Event::ControllerDeviceRemoved { which, .. } => self.controller_removed(which),
                    _ => {}
                }
                event
            },
            |event_type| unsafe {
                sdl2_sys::SDL_HasEvent(event_type as u32) == sdl2_sys::SDL_bool::SDL_TRUE
            },
        );
        self.android_suspended_time += self.game_clock.at(Instant::now()) - self.game_clock.at(started);
        self.enable_event_polling = resume == AndroidResume::Foreground;
        resume
    }

    fn controller_added(&mut self, joystick_idx: u32) {
        let Ok(controller) = self.controller_ctx.open(joystick_idx) else {
            log!("Warning: A new controller was connected, but it couldn't be accessed!");
            return;
        };

        let controller_name = controller.name();
        if env::consts::OS == "android" && controller_name.starts_with("uinput-") {
            log!("ignoring fingerprint device: {}", controller_name);
            return;
        }
        log!(
            "New controller connected: {}. Left stick = device tilt. Right stick = touch input (press the stick or shoulder button to tap/hold).",
            controller_name
        );
        self.controllers.push(controller);
    }
    fn controller_removed(&mut self, instance_id: u32) {
        let Some(idx) = self
            .controllers
            .iter()
            .position(|controller| controller.instance_id() == instance_id)
        else {
            return;
        };
        let controller = self.controllers.remove(idx);
        log!("Warning: Controller disconnected: {}", controller.name());
    }
    pub fn print_accelerometer_notice(&self, options: &Options) {
        log!("This app uses the accelerometer.");

        if !self.controllers.is_empty() && options.analog_stick_tilt_controls {
            log!("Your connected controller's left analog stick will be used for accelerometer simulation.");
            if self.accelerometer.is_some() {
                log!("Disconnect the controller if you want to use your device's accelerometer.");
            }
        } else if self.accelerometer.is_some() {
            log!("Your device's accelerometer will be used for accelerometer simulation.");
            if options.analog_stick_tilt_controls {
                log!("Connect a controller if you would prefer to use an analog stick.");
            }
        } else if self.controllers.is_empty() && options.analog_stick_tilt_controls {
            log!("Connect a controller to get accelerometer simulation.");
        }

        if self.accelerometer.is_none() {
            log!(
                "You can {}hold right click and move the cursor to simulate the accelerometer.",
                if options.analog_stick_tilt_controls {
                    "also "
                } else {
                    ""
                }
            );
        }
    }

    /// Get the real or simulated accelerometer output.
    /// See also [crate::frameworks::uikit::ui_accelerometer].
    pub fn get_acceleration(&self, options: &Options) -> (f32, f32, f32) {
        if self.controllers.is_empty() || !options.analog_stick_tilt_controls {
            if let Some(ref accelerometer) = self.accelerometer {
                let data = accelerometer.get_data().unwrap();
                let sdl2::sensor::SensorData::Accel(data) = data else {
                    panic!();
                };
                let [x, y, z] = data;
                // UIAcceleration reports acceleration towards gravity, but SDL2
                // reports acceleration away from gravity.
                let (x, y, z) = (-x, -y, -z);
                // UIAcceleration reports acceleration in units of g-force, but
                // SDL2 reports acceleration in units of m/s^2.
                let gravity: f32 = 9.80665; // SDL_STANDARD_GRAVITY
                let (x, y, z) = (x / gravity, y / gravity, z / gravity);
                return (x, y, z);
            }
        }

        let (x, y) = if self
            .virtual_accelerometer_last
            .is_some_and(|(_x, _y, right_click_hold)| right_click_hold)
        {
            self.virtual_accelerometer_last
                .map(|(x, y, _right_click_hold)| (x, y))
                .unwrap()
        } else {
            // Get left analog stick input. The range is [-1, 1] on each axis.
            let (x, y, _) = self.get_controller_stick(options, true);
            (x, y)
        };

        // Correct for window rotation
        let [x, y] = self.rotation_matrix().inverse().unwrap().transform([x, y]);
        let (x, y) = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0)); // just in case

        // Let's simulate tilting the device based on the analog stick inputs.
        //
        // If an iPhone is lying flat on its back, level with the ground, and it
        // is on Earth, the accelerometer will report approximately (0, 0, -1).
        // The acceleration x and y axes are aligned with the screen's x and y
        // axes. +x points to the right of the screen, +y points to the top of
        // the screen, and +z points away from the screen. In the example
        // scenario, the z axis is parallel to gravity.

        let gravity: [f32; 3] = [0.0, 0.0, -1.0];

        let neutral_x = options.x_tilt_offset.to_radians();
        let neutral_y = options.y_tilt_offset.to_radians();
        let x_rotation_range = options.x_tilt_range.to_radians() / 2.0;
        let y_rotation_range = options.y_tilt_range.to_radians() / 2.0;
        // (x, y) are swapped because the controller Y axis usually corresponds
        // to forward/backward movement, but rotating about the Y axis means
        // tilting the device left/right.
        let x_rotation = neutral_x - x_rotation_range * y;
        let y_rotation = neutral_y - y_rotation_range * x;
        let matrix =
            Matrix::<3>::y_rotation(y_rotation).multiply(&Matrix::<3>::x_rotation(x_rotation));
        let [x, y, z] = matrix.transform(gravity);

        (x, y, z)
    }

    /// For use when redrawing the screen: Get the cached on-screen position and
    /// press state of the analog stick-controlled virtual cursor, if it is
    /// visible.
    pub fn virtual_cursor_visible_at(&self) -> Option<(f32, f32, bool)> {
        let (x, y, pressed, visible) = self.virtual_cursor_last?;
        if visible {
            // When stickyness is in use, the visual cursor movement appears
            // uncomfortably choppy. Showing the un-sticky position is a bit
            // misleading but it *feels* better, and it is documented.
            if let Some((x_unsticky, y_unsticky, _time)) = self.virtual_cursor_last_unsticky {
                Some((x_unsticky, y_unsticky, pressed))
            } else {
                Some((x, y, pressed))
            }
        } else {
            None
        }
    }

    /// Update the virtual cursor's position, click state and visibility, then
    /// return the new position, pressed state, whether the press state changed
    /// and whether the cursor moved.
    fn update_virtual_cursor(&mut self, options: &Options) -> (f32, f32, bool, bool, bool) {
        // Get right analog stick input. The range is [-1, 1] on each axis.
        let (x, y, pressed) = self.get_controller_stick(options, false);

        // The cursor is intended to only show up once you move the analog stick
        // out of its deadzone, or while the button is held.
        let visible = pressed || x != 0.0 || y != 0.0;

        // Though the analog stick output fits within a square, its actual range
        // is usually a circle enclosed by the square. So we need to cut out the
        // rectangular shape of the screen from that circle within the square.
        let (vx, vy, vw, vh) = self.viewport();
        let (vx, vy, vw, vh) = (vx as f32, vy as f32, vw as f32, vh as f32);

        let (x, y) = {
            // Use Pythagoras's theorem to find the largest size the rectangle
            // can have within the circle.
            let ratio = vw / vh;
            let rect_height = (ratio * ratio + 1.0).powf(-0.5);
            let rect_width = ratio * rect_height;

            let x_abs = x.abs().min(rect_width) / rect_width;
            let y_abs = y.abs().min(rect_height) / rect_height;
            (x_abs.copysign(x), y_abs.copysign(y))
        };

        // Convert to on-screen window co-ordinates
        let x = (x / 2.0 + 0.5) * vw + vx;
        let y = (y / 2.0 + 0.5) * vh + vy;

        let (old_x, old_y, old_pressed, _old_visible) =
            self.virtual_cursor_last.unwrap_or_default();

        let (x, y) = if let Some((smoothing_strength, sticky_radius)) =
            options.stabilize_virtual_cursor
        {
            let new_time = Instant::now();

            let (old_x_unsticky, old_y_unsticky, old_time) = self
                .virtual_cursor_last_unsticky
                .unwrap_or((0.0, 0.0, new_time));

            let delta_t = new_time.saturating_duration_since(old_time).as_secs_f32();

            // Apply a feedback-based smoothing with exponential decay, to try
            // to dampen shakiness in the stick movement.

            let smooth = |old: f32, new: f32| -> f32 {
                if smoothing_strength != 0.0 {
                    let lerp_factor = 1.0 - (0.5_f32).powf(delta_t * (1.0 / smoothing_strength));
                    old + (new - old) * lerp_factor
                } else {
                    new
                }
            };

            let new_x_unsticky = smooth(old_x_unsticky, x);
            let new_y_unsticky = smooth(old_y_unsticky, y);

            self.virtual_cursor_last_unsticky = Some((new_x_unsticky, new_y_unsticky, new_time));

            // Make the reported position "sticky" within a certain radius, i.e.
            // if the new position's distance from the old one is within the
            // radius, report no change in position.

            if (new_x_unsticky - old_x).hypot(new_y_unsticky - old_y) < sticky_radius {
                (old_x, old_y)
            } else {
                (new_x_unsticky, new_y_unsticky)
            }
        } else {
            (x, y)
        };

        self.virtual_cursor_last = Some((x, y, pressed, visible));

        (
            x,
            y,
            pressed,
            pressed != old_pressed,
            x != old_x || y != old_y,
        )
    }

    /// Get the summed X and Y positions and button state of the left or right
    /// analog stick of the game controllers. Each axis value is in the range
    /// [-1, 1].
    fn get_controller_stick(&self, options: &Options, left: bool) -> (f32, f32, bool) {
        fn convert_axis(axis: i16, deadzone: f32) -> f32 {
            assert!(deadzone >= 0.0);
            let axis = ((axis as f32) / (i16::MAX as f32)).clamp(-1.0, 1.0);
            let abs_axis = (axis.abs().max(deadzone) - deadzone) / (1.0 - deadzone);
            abs_axis.copysign(axis)
        }

        let (mut x, mut y) = (0.0, 0.0);
        let mut pressed = false;
        for controller in &self.controllers {
            use sdl2::controller::{Axis, Button};
            let (x_axis, y_axis, button1, button2) = if left {
                (
                    Axis::LeftX,
                    Axis::LeftY,
                    Button::LeftStick,
                    Button::LeftShoulder,
                )
            } else {
                (
                    Axis::RightX,
                    Axis::RightY,
                    Button::RightStick,
                    Button::RightShoulder,
                )
            };
            x += convert_axis(controller.axis(x_axis), options.deadzone);
            y += convert_axis(controller.axis(y_axis), options.deadzone);
            pressed |= controller.button(button1);
            pressed |= controller.button(button2);
        }
        let (x, y) = (x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));

        (x, y, pressed)
    }

    pub fn create_gl_context(&self, version: GLVersion) -> Result<GLContext, String> {
        let attr = self.video_ctx.gl_attr();
        match version {
            GLVersion::GLES30 => {
                attr.set_context_version(3, 0);
                attr.set_context_profile(sdl2::video::GLProfile::GLES);
            }
            GLVersion::GLES11 => {
                attr.set_context_version(1, 1);
                attr.set_context_profile(sdl2::video::GLProfile::GLES);
            }
            GLVersion::GL21Compat => {
                attr.set_context_version(2, 1);
                attr.set_context_profile(sdl2::video::GLProfile::Compatibility);
            }
        }

        let gl_ctx = self.window.gl_create_context()?;

        Ok(GLContext(gl_ctx))
    }

    pub fn gl_get_proc_address(&self, procname: &str) -> *const std::ffi::c_void {
        // For some reason, rust-sdl2 uses *const (), but () is not meant to be
        // used for void pointees (just void results), so let's fix that.
        self.video_ctx.gl_get_proc_address(procname) as *const _
    }

    pub fn set_share_with_current_context(&self, value: bool) {
        self.video_ctx
            .gl_attr()
            .set_share_with_current_context(value)
    }

    pub unsafe fn make_gl_context_current(&self, gl_ctx: &GLContext) {
        self.window.gl_make_current(&gl_ctx.0).unwrap();
    }

    /// Make the internal OpenGL ES context (for splash screen and UI rendering)
    /// current.
    #[must_use]
    pub fn make_internal_gl_ctx_current<'win>(&'win mut self) -> Box<dyn GLES + 'win> {
        // The invariant is held up here - since the instance we return is
        // bound to the lifetime of window, it can't outlive the internal GL
        // context and can't outlive the window.
        let gl_ins = unsafe {
            self.internal_gl_ins
                .as_mut()
                .unwrap()
                .make_current_unchecked_for_window(
                    &mut |gl_ctx| self.window.gl_make_current(&gl_ctx.0).unwrap(),
                    &mut |s| self.video_ctx.gl_get_proc_address(s) as *const _,
                )
        };
        gl_ins
    }

    fn display_splash(&mut self) {
        assert!(self.splash_image.is_some());

        // OpenGL ES expects bottom-to-top row order for image data, but our
        // image data will be top-to-bottom. A reflection transform compensates.
        let matrix = self.rotation_matrix().multiply(&Matrix::y_flip());
        let ((vx, vy, vw, vh), nearest) = self.viewport_and_filter();
        let viewport = (vx, vy + self.viewport_y_offset(), vw, vh);

        let image = self.splash_image.as_ref().unwrap();

        unsafe {
            let mut gl_ctx = self
                .internal_gl_ins
                .as_mut()
                .unwrap()
                .make_current_unchecked_for_window(
                    &mut |gl_ctx| self.window.gl_make_current(&gl_ctx.0).unwrap(),
                    &mut |s| self.video_ctx.gl_get_proc_address(s) as *const _,
                );

            use crate::gles::gles11_raw as gles11; // constants only

            let mut texture = 0;
            gl_ctx.GenTextures(1, &mut texture);
            gl_ctx.BindTexture(gles11::TEXTURE_2D, texture);
            let (width, height) = image.dimensions();
            gl_ctx.TexImage2D(
                gles11::TEXTURE_2D,
                0,
                gles11::RGBA as _,
                width as _,
                height as _,
                0,
                gles11::RGBA,
                gles11::UNSIGNED_BYTE,
                image.pixels().as_ptr() as *const _,
            );
            set_presentation_filter(gl_ctx.as_mut(), nearest);

            present_frame(
                gl_ctx.as_mut(),
                viewport,
                matrix,
                /* virtual_cursor_visible_at: */ None,
                /* upscale: */ None,
                /* notice: */ None,
            );

            gl_ctx.DeleteTextures(1, &texture);
        };

        self.window.gl_swap_window();

        // hold onto GL context so the image doesn't disappear, and hold
        // onto image so we can rotate later if necessary
    }

    /// Swap front-buffer and back-buffer so the result of OpenGL rendering is
    /// presented.
    pub fn swap_window(&self) {
        self.window.gl_swap_window();
    }

    fn toggle_fullscreen(&mut self) {
        use sdl2::video::FullscreenType;

        let new_mode = if self.fullscreen {
            FullscreenType::Off
        } else {
            FullscreenType::Desktop
        };
        if let Err(error) = self.window.set_fullscreen(new_mode) {
            log!("Could not change fullscreen mode: {error}");
            return;
        }
        self.fullscreen = new_mode == FullscreenType::Desktop;
        if self.fullscreen {
            self.upscale = UpscaleMode::Anime4K;
            self.integer_scaling = false;
        }
        if !self.fullscreen {
            let expected =
                size_for_orientation(self.device_family, self.device_orientation, self.scale_hack);
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            fit_window_to_work_area(&mut self.window, expected, false);
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            if self.window.size() != expected {
                if let Err(error) = self.window.set_size(expected.0, expected.1) {
                    log!("Could not restore window size: {error}");
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            self.max_height = self.window.size().1;
            self.viewport_y_offset = 0;
        }
        log!("Desktop fullscreen: {}", self.fullscreen);
        if self.splash_image.is_some() {
            self.display_splash();
        }
    }

    /// Consider the emulated device to be rotated to a particular orientation.
    ///
    /// On a PC or laptop, this will make the window be rotated so the app
    /// content appears upright. On a mobile device, this might do something
    /// else, because the user can physically rotate the screen.
    pub fn rotate_device(&mut self, new_orientation: DeviceOrientation) {
        assert!(self.on_main_stack);
        if new_orientation == self.device_orientation {
            return;
        }

        if !self.fullscreen && !Self::rotatable_fullscreen() {
            let (width, height) = if Self::rotatable_fullscreen() {
                set_sdl2_orientation(new_orientation);
                rotate_fullscreen_size(new_orientation, self.window.size())
            } else {
                size_for_orientation(self.device_family, new_orientation, self.scale_hack)
            };

            // macOS quirk: when resizing the window, the new framebuffer's size
            // is apparently max(new_size, old_size) in each dimension, but the
            // viewport is positioned wrong on the y axis for some reason, so we
            // need to apply an offset.
            // Recreating the OpenGL context was an alternative workaround, but
            // that apparently stops other OpenGL contexts drawing to the
            // framebuffer!
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            fit_window_to_work_area(&mut self.window, (width, height), false);
            #[cfg(not(any(target_os = "windows", target_os = "macos")))]
            self.window.set_size(width, height).unwrap();
            #[cfg(target_os = "macos")]
            {
                let height = self.window.size().1;
                self.max_height = self.max_height.max(height);
                self.viewport_y_offset = self.max_height - height;
            }
        }

        if Self::rotatable_fullscreen() {
            set_sdl2_orientation(new_orientation);
            // Hack: from reading SDL2's source code, it seems that SDL2 will
            // only re-do the orientation when changing whether a window is
            // "resizeable" (can be rotated). You can't set the resizeable state
            // on a fullscreen window, so it must be temporarily stop being
            // fulscreen.
            // Apparently, doing this does result in resizing the window.
            self.window
                .set_fullscreen(sdl2::video::FullscreenType::Off)
                .unwrap();
            unsafe {
                let window_raw = self.window.raw();
                sdl2_sys::SDL_SetWindowResizable(window_raw, sdl2_sys::SDL_bool::SDL_FALSE);
                sdl2_sys::SDL_SetWindowResizable(window_raw, sdl2_sys::SDL_bool::SDL_TRUE);
            }
            self.window
                .set_fullscreen(sdl2::video::FullscreenType::True)
                .unwrap();
        }

        self.device_orientation = new_orientation;

        if self.splash_image.is_some() {
            self.display_splash();
        }
    }

    pub fn device_family(&self) -> DeviceFamily {
        self.device_family
    }

    /// Returns the current device orientation
    pub fn current_rotation(&self) -> DeviceOrientation {
        self.device_orientation
    }

    /// Get the size in pixels of the window without rotation or scaling.
    ///
    /// The aspect ratio, scale and orientation reflect the guest app's view of
    /// the world.
    pub fn size_unrotated_unscaled(&self) -> (u32, u32) {
        size_for_orientation(
            self.device_family,
            DeviceOrientation::Portrait,
            NonZeroU32::new(1).unwrap(),
        )
    }

    /// Get the region of the on-screen window (x, y, width, height) used to
    /// display the app content.
    ///
    /// The aspect ratio of this region always reflects the guest app's view of
    /// the world, but the scale and orientation might not.
    pub fn viewport(&self) -> (u32, u32, u32, u32) {
        self.viewport_and_filter().0
    }

    pub(crate) fn frame_notice(&self) -> Option<FrameNotice> {
        self.notice.filter(|(until, _)| Instant::now() < *until).map(|(_, notice)| notice)
    }

    /// Viewport and whether whole-pixel nearest-neighbor scaling is possible.
    pub fn viewport_and_filter(&self) -> ((u32, u32, u32, u32), bool) {
        let drawable = self.window.drawable_size();
        if !self.fullscreen && !Self::rotatable_fullscreen() {
            return ((0, 0, drawable.0, drawable.1), false);
        }
        let (app_width, app_height) =
            size_for_orientation(self.device_family, self.device_orientation, self.scale_hack);
        fullscreen_viewport(
            (
                app_width * self.backing_scale,
                app_height * self.backing_scale,
            ),
            drawable,
            self.integer_scaling,
        )
    }

    /// Special offset to add to y co-ordinates, only when drawing to screen.
    pub fn viewport_y_offset(&self) -> u32 {
        #[cfg(target_os = "macos")]
        {
            let (_, height) = self.window.size();
            let (_, drawable_height) = self.window.drawable_size();
            return self.viewport_y_offset * drawable_height / height.max(1);
        }
        #[cfg(not(target_os = "macos"))]
        return 0;
    }

    /// Transformation matrix for transforming between the window's co-ordinate
    /// space and the app's original co-ordinate space when rotation is in use
    /// (see [Self::rotate_device]). This returns a matrix appropriate for
    /// rotating texture co-ordinates to display the image in the window; when
    /// rotating input co-ordinates, invert the matrix.
    pub fn rotation_matrix(&self) -> Matrix<2> {
        match self.device_orientation {
            DeviceOrientation::Portrait => Matrix::identity(),
            DeviceOrientation::PortraitUpsideDown => Matrix::z_rotation(PI),
            DeviceOrientation::LandscapeLeft => Matrix::z_rotation(-FRAC_PI_2),
            DeviceOrientation::LandscapeRight => Matrix::z_rotation(FRAC_PI_2),
        }
    }

    pub fn is_screen_saver_enabled(&self) -> bool {
        self.video_ctx.is_screen_saver_enabled()
    }
    pub fn set_screen_saver_enabled(&mut self, enabled: bool) {
        assert!(self.on_main_stack);
        match enabled {
            true => self.video_ctx.enable_screen_saver(),
            false => self.video_ctx.disable_screen_saver(),
        }
    }

    pub fn start_text_input(&self) {
        assert!(self.on_main_stack);
        self.editing_text.set(true);
        unsafe {
            sdl2_sys::SDL_StartTextInput();
        }
    }
    pub fn stop_text_input(&self) {
        assert!(self.on_main_stack);
        self.editing_text.set(false);
        unsafe {
            sdl2_sys::SDL_StopTextInput();
        }
    }

    pub fn on_main_stack(&self) -> bool {
        self.on_main_stack
    }
}

pub fn open_url(env: &mut Environment, url: &str) -> Result<(), String> {
    env.on_parent_stack_in_coroutine(|_, _| sdl2::url::open_url(url).map_err(|e| e.to_string()))
}

/// Show an SDL messagebox for an error (typically after a panic).
///
/// The window argument allows for passing in the parent window for the
/// messagebox, which is not required but should be done if possible.
pub fn show_error_messagebox(window: Option<&Window>, error_message: &str) {
    assert!(window.is_none_or(|win| win.on_main_stack));
    use sdl2::messagebox;
    let mbox = [
        messagebox::ButtonData {
            flags: messagebox::MessageBoxButtonFlag::NOTHING,
            button_id: 0,
            text: "Open touchHLE directory",
        },
        messagebox::ButtonData {
            flags: messagebox::MessageBoxButtonFlag::NOTHING,
            button_id: 1,
            text: "Close",
        },
    ];

    let Ok(clicked_button) = messagebox::show_message_box(
        messagebox::MessageBoxFlag::ERROR,
        &mbox,
        "touchHLE crashed!",
        &format!("touchHLE crashed with the following error: {error_message}"),
        window.map(|win| &win.window),
        None,
    ) else {
        panic!("Failed to show message box!");
    };

    match clicked_button {
        messagebox::ClickedButton::CloseButton => {}
        messagebox::ClickedButton::CustomButton(button) => {
            match button.button_id {
                // Open data directory (contains log file on android)
                0 => match crate::paths::url_for_opening_user_data_dir() {
                    Ok(url) => {
                        if let Err(e) = sdl2::url::open_url(&url).map_err(|e| e.to_string()) {
                            echo!("Couldn't open file manager at {:?}: {}", url, e);
                        } else {
                            echo!("Opened file manager at {:?}, exiting.", url);
                        }
                    }
                    Err(e) => echo!("Couldn't open file manager: {}", e),
                },
                // Close
                1 => {}
                _ => unreachable!(),
            }
        }
    }
}

/// Get current battery state from SDL2.
///
/// Returns:
/// - pct: i32 - percentage of battery remaining.
/// - status: [BatteryState] - the current status of the battery
///   (unplugged, charging, full, etc.)
pub fn get_battery_status() -> (i32, BatteryState) {
    if env::consts::OS == "android" {
        log_once!(
            "Warning: get_battery_status on Android, returning fully charged to avoid SDL crash"
        );
        // Android_JNI_GetPowerInfo is crashing with `JNI DETECTED ERROR IN
        // APPLICATION: JNI ERROR (app bug): jobject is an invalid JNI
        // transition frame reference: 0x7b1bc0c7a0 (use of invalid jobject)`
        // TODO: See if updating SDL fixes that
        return (100, BatteryState::Full);
    }
    let mut pct = 0;
    // Unfortunately, Rust-SDL2 does not expose this function yet.
    // iPhoneOS does not measure the battery in seconds remaining,
    // so we discard this argument.
    let status = unsafe { sdl2_sys::SDL_GetPowerInfo(null_mut(), &mut pct) };
    (
        pct,
        match status {
            SDL_PowerState::SDL_POWERSTATE_UNKNOWN => BatteryState::Unknown,
            SDL_PowerState::SDL_POWERSTATE_ON_BATTERY => BatteryState::OnBattery,
            SDL_PowerState::SDL_POWERSTATE_NO_BATTERY => BatteryState::NoBattery,
            SDL_PowerState::SDL_POWERSTATE_CHARGING => BatteryState::Charging,
            SDL_PowerState::SDL_POWERSTATE_CHARGED => BatteryState::Full,
        },
    )
}

pub fn get_preferred_language_codes(env: &mut Environment) -> Vec<String> {
    env.on_parent_stack_in_coroutine(|_, _| {
        sdl2::locale::get_preferred_locales()
            .map(|loc| loc.lang)
            .collect()
    })
}

pub fn get_preferred_country_codes(env: &mut Environment) -> Vec<String> {
    env.on_parent_stack_in_coroutine(|_, _| {
        sdl2::locale::get_preferred_locales()
            .filter_map(|loc| loc.country)
            .collect()
    })
}

/// Exercise AppKit on the process main thread, as required for native windows.
#[cfg(target_os = "macos")]
pub(crate) fn check_macos_work_area() -> Result<(), String> {
    extern "C" { fn hunter_probe_window_fits() -> bool; }
    let options = Options {
        device_family: Some(DeviceFamily::iPad), initial_orientation: DeviceOrientation::LandscapeLeft,
        scale_hack: NonZeroU32::new(2).unwrap(), ..Options::default()
    };
    let mut win = Window::new("Hunter Island work-area test", None, None, &options);
    let check = |win: &mut Window| -> Result<(), String> {
        for _ in 0..120 {
            win.event_pump.pump_events();
            if unsafe { hunter_probe_window_fits() } { return Ok(()); }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(format!("macOS window extends outside the work area: {:?} {:?}", win.window.position(), win.window.size()))
    };
    check(&mut win)?;
    win.rotate_device(DeviceOrientation::Portrait);
    check(&mut win)?;
    win.rotate_device(DeviceOrientation::LandscapeLeft);
    check(&mut win)?;
    win.toggle_fullscreen();
    if !win.fullscreen || win.upscale != UpscaleMode::Anime4K { return Err("Fullscreen did not select Anime4K".into()); }
    win.toggle_fullscreen();
    check(&mut win)?;
    echo!("Native macOS 2x window, rotation, fullscreen and restoration verified.");
    Ok(())
}

#[test]
fn speed_keys_accept_number_row_and_keypad_without_shortcut_modifiers() {
    use sdl2::keyboard::{Keycode, Mod};
    assert_eq!(speed_key(Keycode::Num1, Mod::NOMOD), Some(false));
    assert_eq!(speed_key(Keycode::Kp1, Mod::NUMMOD), Some(false));
    assert_eq!(speed_key(Keycode::Num2, Mod::CAPSMOD), Some(true));
    assert_eq!(speed_key(Keycode::Kp2, Mod::NUMMOD), Some(true));
    assert_eq!(speed_key(Keycode::Num2, Mod::LCTRLMOD), None);
    assert_eq!(speed_key(Keycode::Num1, Mod::LSHIFTMOD), None);
    assert_eq!(speed_key(Keycode::F9, Mod::NOMOD), None);
}

#[cfg(all(test, target_os = "windows"))]
#[test]
#[ignore = "opens a native OpenGL window on the interactive desktop"]
fn desktop_shortcuts_change_sdl_window_mode_and_preserve_mouse_mapping() {
    use sdl2::event::Event as SdlEvent;
    use sdl2::keyboard::{Keycode, Mod, Scancode};
    use sdl2::video::FullscreenType;

    let options = Options {
        device_family: Some(DeviceFamily::iPad),
        scale_hack: NonZeroU32::new(2).unwrap(),
        initial_orientation: DeviceOrientation::LandscapeLeft,
        ..Options::default()
    };
    let mut window = Window::new("touchHLE fullscreen controls test", None, None, &options);
    let assert_decorated_window_fits = |window: &Window| {
        let win = &window.window;
        let work = win.subsystem().display_usable_bounds(win.display_index().unwrap()).unwrap();
        let (top, left, bottom, right) = window_borders(win).unwrap();
        let (x, y) = win.position();
        let (w, h) = win.size();
        assert!(top > bottom, "missing native caption: {top}, {bottom}");
        assert!(x - i32::from(left) >= work.x() && y - i32::from(top) >= work.y());
        assert!(x + w as i32 + i32::from(right) <= work.right());
        assert!(y + h as i32 + i32::from(bottom) <= work.bottom());
        assert_eq!(win.fullscreen_state(), FullscreenType::Off);
    };
    assert_decorated_window_fits(&window);
    let initial_size = window.window.size();
    window.rotate_device(DeviceOrientation::Portrait);
    assert_decorated_window_fits(&window);
    window.rotate_device(DeviceOrientation::LandscapeLeft);
    assert_decorated_window_fits(&window);
    let events = window._sdl_ctx.event().unwrap();
    let window_id = window.window.id();
    let key = |window: &mut Window, keycode, scancode, repeat| {
        events
            .push_event(SdlEvent::KeyDown {
                timestamp: 0,
                window_id,
                keycode: Some(keycode),
                scancode: Some(scancode),
                keymod: Mod::NOMOD,
                repeat,
            })
            .unwrap();
        window.last_polled = Instant::now() - Duration::from_secs(1);
        window.poll_for_events(&options);
    };

    key(&mut window, Keycode::Num1, Scancode::Num1, false);
    assert_eq!(window.frame_notice(), Some(FrameNotice::Speed(3)));
    key(&mut window, Keycode::Num1, Scancode::Num1, true);
    assert_eq!(window.frame_notice(), Some(FrameNotice::Speed(3)));
    window.start_text_input();
    key(&mut window, Keycode::Num2, Scancode::Num2, false);
    assert_eq!(window.frame_notice(), Some(FrameNotice::Speed(3)));
    window.stop_text_input();
    key(&mut window, Keycode::Num2, Scancode::Num2, false);
    assert_eq!(window.frame_notice(), Some(FrameNotice::Speed(4)));
    key(&mut window, Keycode::F11, Scancode::F11, false);
    assert_eq!(window.window.fullscreen_state(), FullscreenType::Desktop);
    key(&mut window, Keycode::F11, Scancode::F11, true);
    assert_eq!(window.window.fullscreen_state(), FullscreenType::Desktop);

    key(&mut window, Keycode::F10, Scancode::F10, false);
    let (viewport, nearest) = window.viewport_and_filter();
    assert_eq!(
        (viewport, nearest),
        fullscreen_viewport((2048, 1536), window.window.drawable_size(), true)
    );
    let (vx, vy, vw, vh) = viewport;
    let (width, height) = window.window.size();
    let (drawable_width, drawable_height) = window.window.drawable_size();
    events
        .push_event(SdlEvent::MouseButtonDown {
            timestamp: 0,
            window_id,
            which: 0,
            mouse_btn: MouseButton::Left,
            clicks: 1,
            x: ((vx + vw / 2) * width / drawable_width) as i32,
            y: ((vy + vh / 2) * height / drawable_height) as i32,
        })
        .unwrap();
    window.last_polled = Instant::now() - Duration::from_secs(1);
    window.poll_for_events(&options);
    let coords = std::iter::from_fn(|| window.pop_event())
        .find_map(|event| match event {
            Event::TouchesDown(points) => points.get(&FingerId::Mouse).copied(),
            _ => None,
        })
        .expect("mouse press did not reach the guest");
    assert!((coords.0 - 384.0).abs() <= 1.0 && (coords.1 - 512.0).abs() <= 1.0);

    key(&mut window, Keycode::F11, Scancode::F11, false);
    assert_eq!(window.window.fullscreen_state(), FullscreenType::Off);
    assert_decorated_window_fits(&window);
    assert_eq!(window.window.size(), initial_size);

    // F9 from the window (with integer scaling remembered) should immediately
    // switch to fit-to-screen FSR, and further presses cycle effective filters.
    key(&mut window, Keycode::F9, Scancode::F9, false);
    assert_eq!(window.window.fullscreen_state(), FullscreenType::Desktop);
    assert!(!window.integer_scaling);
    assert_eq!(window.upscale, UpscaleMode::Anime4K);
    assert_eq!(window.frame_notice(), Some(FrameNotice::Filter));
    key(&mut window, Keycode::F9, Scancode::F9, true);
    assert_eq!(window.upscale, UpscaleMode::Anime4K);
    key(&mut window, Keycode::F9, Scancode::F9, false);
    assert_eq!(window.upscale, UpscaleMode::Fsrcnnx);
    key(&mut window, Keycode::F9, Scancode::F9, false);
    assert_eq!(window.upscale, UpscaleMode::Bilinear);
    key(&mut window, Keycode::F9, Scancode::F9, false);
    assert_eq!(window.upscale, UpscaleMode::Fsr);
    key(&mut window, Keycode::F9, Scancode::F9, false);
    assert_eq!(window.upscale, UpscaleMode::FsrSharpened);
    key(&mut window, Keycode::F10, Scancode::F10, false);
    assert!(window.integer_scaling);
    key(&mut window, Keycode::F9, Scancode::F9, false);
    assert!(!window.integer_scaling);
    assert_eq!(window.upscale, UpscaleMode::Anime4K);
}
