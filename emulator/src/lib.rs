/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! touchHLE is a high-level emulator (HLE) for early iOS apps.
//!
//! In various places, the terms "guest" and "host" are used to distinguish
//! between the emulated application (the "guest") and the emulator itself (the
//! "host"), and more generally, their different environments.
//! For example:
//! - The guest is a 32-bit application, so a "guest pointer" is 32 bits.
//! - The host is a 64-bit application, so a "host pointer" is 64 bits.
//! - The guest can only directly access "guest memory".
//! - The host can access both "guest memory" and "host memory".
//! - A "guest function" is emulated Arm code, usually from the app binary.
//! - A "host function" is a Rust function that is part of this emulator.

// Allow the crate to have a non-snake-case name (touchHLE).
// This also allows items in the crate to have non-snake-case names.
#![allow(non_snake_case)]
// The documentation for this crate is intended to include private items.
// rustdoc complains about some public macros that link to private items, but
// we're forced to make those macros public by the weird macro scoping rules,
// so this warning is unhelpful.
#![allow(rustdoc::private_intra_doc_links)]

#[macro_use]
mod log;
mod abi;
#[cfg(any(target_os = "android", test))]
mod android_entry;
mod audio;
mod bundle;
mod cpu;
mod debug;
mod dyld;
mod drawable_size;
mod environment;
mod font;
mod frameworks;
mod fs;
mod game_clock;
mod gdb;
mod gles;
mod image;
mod hd_textures;
mod hunter_statistics;
mod text_atlas;
mod libc;
mod licenses;
mod mach_o;
mod matrix;
mod mem;
mod objc;
mod options;
mod paths;
pub mod preservation;
mod monster_origin;
mod expansion;
mod expedition_achievements;
mod expedition_endgame;
mod expedition_rewards;
mod gravestone;
mod test_profile;
#[cfg(any(test, target_os = "android"))]
mod save_validation;
mod stack;
mod window;

// Environment is used very frequently used and used to be in this module, so
// it is re-exported to avoid having to update lots of imports. The other things
// probably shouldn't be, but they need a new home (TODO).
// Unlike its siblings, this module should be considered private and only used
// via re-exports.
use environment::{Environment, MutexId, MutexType, ThreadId, PTHREAD_MUTEX_DEFAULT};

use std::path::PathBuf;

pub use touchHLE_version::*;

/// This is the true entry point on Android (SDLActivity calls it after
/// initialization). On other platforms the true entry point is in src/bin.rs.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "C" fn SDL_main(
    argc: std::ffi::c_int,
    argv: *const *const std::ffi::c_char,
) -> std::ffi::c_int {
    // Rust's default panic handler prints to stderr, but on Android that just
    // gets discarded, so we set a custom hook to make debugging easier.
    std::panic::set_hook(Box::new(|info| {
        let payload = if let Some(s) = info.payload().downcast_ref::<&str>() {
            s
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s
        } else {
            "(non-string payload)"
        };
        if let Some(location) = info.location() {
            echo!("Panic at {}: {}", location, payload);
        } else {
            echo!("Panic: {}", payload);
        }
    }));

    // SDL supplies argv[0], followed by MainActivity.getArguments(). Preserve
    // the inspected game path and compatibility options passed by our launcher.
    let result = unsafe { android_entry::arguments(argc, argv) }
        .and_then(|args| main(args.into_iter()));
    match result {
        Ok(_) => { echo!("touchHLE finished"); 0 },
        Err(e) => { echo!("touchHLE errored: {e:?}"); 1 },
    }
}

const USAGE: &str = "\
Usage:
    touchHLE [PATH] [OPTIONS]

PATH should be a path to a .app bundle or .ipa file.

If no app path or special option is specified, a GUI app picker is displayed.

Special options:
    --help
        Display this help text.

    --copyright
        Display copyright, authorship and license information.

    --info
        Print basic information about the app bundle without running the app.

    --test-gles2-shaders
        Run the experimental shader/render/readback probe, without an app.

    --test-keychain-write / --test-keychain-read
        Write, then reopen/check/delete a separate app-local storage fixture.
";

fn check_roguelike_options(options: &options::Options) -> Result<(), String> {
    if options.hunter_roguelike && (options.hunter_test_save || options.hunter_level1_save
        || options.hunter_triple99_save || options.hunter_rare_dragons
        || options.hunter_silver_exchange || options.hunter_gravestone_codes) {
        return Err("Roguelike cannot be combined with resource or collection mods.".into());
    }
    Ok(())
}

fn apply_options<F: std::io::Read, P: std::fmt::Display>(
    file: F,
    path: P,
    options: &mut options::Options,
    app_id: &str,
) -> Result<(), String> {
    match options::get_options_from_file(file, app_id) {
        Ok(Some(options_string)) => {
            echo!(
                "Using options from {} for this app: {}",
                path,
                options_string
            );
            for option_arg in options_string.split_ascii_whitespace() {
                match options.parse_argument(option_arg) {
                    Ok(true) => (),
                    Ok(false) => return Err(format!("Unknown option {option_arg:?}")),
                    Err(err) => return Err(format!("Invalid option {option_arg:?}: {err}")),
                }
            }
        }
        Ok(None) => {
            echo!("No options found for this app in {}", path);
        }
        Err(e) => {
            echo!("Warning: {}", e);
        }
    }
    Ok(())
}
fn resolve_options(
    mut options: options::Options,
    requested: &options::Options,
    cli: &[String],
) -> Result<options::Options, String> {
    let expansion = requested.zalibas_expansion;
    let roguelike = requested.hunter_roguelike;
    let test_mode = test_profile::Mode::from_options(requested)?;
    for arg in cli {
        if !options.parse_argument(arg)? {
            return Err(format!("Unknown option {arg:?}"));
        }
    }
    if options.zalibas_expansion != expansion {
        return Err("Select Zalibas Expansion in the launcher or command line.".into());
    }
    if options.hunter_roguelike != roguelike {
        return Err("Select Roguelike in the launcher or command line; options files cannot change its save directory.".into());
    }
    if options.expansion_copy_campaign != requested.expansion_copy_campaign {
        return Err("Choose how to initialize the Expansion campaign in the launcher or command line.".into());
    }
    check_roguelike_options(&options)?;
    if test_profile::Mode::from_options(&options)? != test_mode {
        return Err("Select the testing collection in the launcher or command line; options files cannot change its save directory.".into());
    }
    Ok(options)
}

/// Diagnostics can distinguish the launcher selection from the options that
/// actually reached the engine. Only report known flags, never arguments or paths.
fn launch_settings(o: &options::Options) -> serde_json::Value {
    use gles::present::UpscaleMode;
    let active: Vec<_> = [
        (o.zalibas_expansion, "--zalibas-expansion"),
        (o.hunter_roguelike, "--hunter-roguelike"),
        (o.hunter_hardmode_v6 || o.hunter_roguelike, "--hunter-hardmode-v6"),
        (o.hunter_xp_share, "--hunter-xp-share"),
        (o.hunter_hd_textures, "--hunter-hd-textures"),
        (o.scale_hack.get() == 2, "--scale-hack=2"),
        (o.hunter_additional_arena || o.zalibas_expansion, "--hunter-additional-arena-fights"),
        (o.hunter_no_arena_cooldown, "--hunter-no-arena-cooldown"),
        (o.hunter_rare_dragons, "--hunter-rare-dragons"),
        (o.hunter_silver_exchange, "--hunter-silver-exchange"),
        (o.hunter_test_save, "--hunter-test-save"),
        (o.hunter_level1_save, "--hunter-level1-save"),
        (o.hunter_triple99_save, "--hunter-triple99-save"),
        (o.hunter_gravestone_codes, "--hunter-gravestone-codes"),
    ].into_iter().filter_map(|(on, name)| on.then_some(name)).collect();
    let filter = match o.upscale {
        UpscaleMode::Bilinear => "bilinear",
        UpscaleMode::Fsr => "fsr",
        UpscaleMode::FsrSharpened => "fsr-sharpened",
        UpscaleMode::Anime4K => "anime4k",
        UpscaleMode::Fsrcnnx => "fsrcnnx",
    };
    serde_json::json!({
        "active_mods": active, "output_filter": filter,
        "scale": o.scale_hack.get(), "fullscreen": o.fullscreen,
        "integer_scaling": o.integer_scaling,
    })
}

fn load_options(app_id: &str, requested: &options::Options, cli: &[String]) -> Result<options::Options, String> {
    let mut resolved = options::Options::default();
    let default_options_path = paths::DEFAULT_OPTIONS_FILE;
    match paths::ResourceFile::open(default_options_path) {
        Ok(mut file) => apply_options(file.get(), default_options_path, &mut resolved, app_id)?,
        Err(err) => echo!("Warning: Could not open {}: {}", default_options_path, err),
    }
    let user_options_path = paths::user_data_base_path().join(paths::USER_OPTIONS_FILE);
    match std::fs::File::open(&user_options_path) {
        Ok(file) => apply_options(file, user_options_path.display(), &mut resolved, app_id)?,
        Err(err) => echo!(
            "Warning: Could not open {}: {}",
            user_options_path.display(),
            err
        ),
    }
    echo!();
    resolve_options(resolved, requested, cli)
}

#[cfg(test)]
mod startup_tests {
    use super::*;

    fn resolve(file: &str, cli: &[&str]) -> Result<options::Options, String> {
        let mut requested = options::Options::default();
        let args: Vec<_> = cli.iter().map(|arg| arg.to_string()).collect();
        for arg in &args {
            assert!(requested.parse_argument(arg)?);
        }
        let mut parsed = options::Options::default();
        let data = format!("other: --hunter-roguelike\npockettrend.hunterisland: {file}");
        apply_options(data.as_bytes(), "test", &mut parsed, "pockettrend.hunterisland")?;
        resolve_options(parsed, &requested, &args)
    }

    #[test]
    fn resource_flags_and_aliases_resolve_before_overlays() {
        for hard in ["--hunter-hardmode-v6", "--hunter-hardmode-v2"] {
            let file = format!("{hard} --hunter-gravestone-codes --preferred-languages=fr");
            let opts = resolve(&file, &["--zalibas-expansion","--preferred-languages=de"]).unwrap();
            assert!(opts.zalibas_expansion && opts.hunter_hardmode_v6 && opts.hunter_gravestone_codes);
            assert_eq!(launch_settings(&opts)["active_mods"], serde_json::json!([
                "--zalibas-expansion", "--hunter-hardmode-v6",
                "--hunter-additional-arena-fights", "--hunter-gravestone-codes"
            ]));
            assert_eq!(opts.preferred_languages.unwrap(), ["de"]);
        }
        assert!(resolve("--hunter-gravestone-codes", &[]).unwrap().hunter_gravestone_codes);
        assert!(resolve("--hunter-gravestone-codes", &["--hunter-roguelike"]).is_err());
    }

    #[test]
    fn option_files_cannot_silently_change_save_destinations() {
        for file in ["--hunter-roguelike", "--zalibas-expansion", "--hunter-test-save",
                     "--hunter-level1-save", "--hunter-triple99-save", "--expansion-copy-campaign",
                     "--expansion-new-campaign"] {
            assert!(resolve(file, &[]).is_err(), "{file}");
        }
    }
}

pub fn main<T: Iterator<Item = String>>(mut args: T) -> Result<(), String> {
    echo!(
        "touchHLE {}{}{} — https://touchhle.org/",
        branding(),
        if branding().is_empty() { "" } else { " " },
        VERSION,
    );
    if GITHUB_RUN_ID.is_some() && !branding().is_empty() {
        echo!(
            "Built from branch {:?} of {:?} by GitHub Actions workflow run {}/{}/actions/runs/{}.",
            GITHUB_REF_NAME.unwrap(),
            GITHUB_REPOSITORY.unwrap(),
            GITHUB_SERVER_URL.unwrap(),
            GITHUB_REPOSITORY.unwrap(),
            GITHUB_RUN_ID.unwrap()
        );
    }
    echo!();

    {
        let base_path = paths::user_data_base_path();
        log!("Base path for touchHLE files: {}", base_path.display());
        paths::prepopulate_user_data_dir();
    }

    let _ = args.next().unwrap(); // skip argv[0]

    let mut bundle_path: Option<PathBuf> = None;
    let mut just_info = false;
    let mut option_args = Vec::new();
    let mut options = options::Options::default();
    let mut app_args = None::<Vec<String>>;

    for arg in args {
        if let Some(ref mut app_args) = app_args {
            app_args.push(arg);
        } else if arg == "--args" {
            app_args = Some(Vec::new());
        } else if arg == "--help" {
            echo!("{}", USAGE);
            echo!("{}", options::OPTIONS_HELP);
            return Ok(());
        } else if arg == "--copyright" {
            echo!("{}", licenses::get_text());
            return Ok(());
        } else if arg == "--test-gles2-shaders" {
            #[cfg(target_os = "macos")]
            window::check_macos_work_area()?;
            return gles::gles2_shaders::render_probe();
        } else if arg == "--test-audio-buffering" {
            return frameworks::audio_toolbox::audio_queue::buffering_probe();
        } else if arg == "--test-keychain-write" {
            return frameworks::security::persistence_probe(true);
        } else if arg == "--test-keychain-read" {
            return frameworks::security::persistence_probe(false);
        } else if arg == "--test-dispatch-blocks" {
            return libc::dispatch::framework_probe();
        } else if arg == "--test-window-root" {
            return frameworks::uikit::ui_view::ui_window::framework_probe();
        } else if arg == "--test-dyld-constants" {
            return dyld::constant_binding_framework_probe();
        } else if arg == "--test-kvc" {
            return objc::key_value_coding::framework_probe();
        } else if arg == "--test-regex" {
            return frameworks::foundation::ns_regular_expression::framework_probe();
        } else if arg == "--test-invocation" {
            return frameworks::foundation::ns_invocation::framework_probe();
        } else if arg == "--test-operation-queues" {
            return frameworks::foundation::ns_operation::framework_probe();
        } else if arg == "--info" {
            just_info = true;
        // Parse an option and store a backup in option_args so that we can
        // reapply them after file options are loaded. This ensures that
        // command line options take precedence over file options.
        } else if options.parse_argument(&arg)? {
            option_args.push(arg);
        } else if bundle_path.is_none() {
            bundle_path = Some(PathBuf::from(arg));
        } else {
            echo!("{}", USAGE);
            echo!("{}", options::OPTIONS_HELP);
            return Err(format!("Unexpected argument: {arg:?}"));
        }
    }

    if options.dumping_options.symbols {
        let mut file = std::fs::File::create(&options.dumping_file).map_err(|e| e.to_string())?;
        dyld::Dyld::dump_host_symbols(&mut file).unwrap();
        return Ok(());
    }

    let bundle_path = if let Some(bundle_path) = bundle_path {
        bundle_path
    } else {
        let mut options = options::Options::default();
        // Apply command-line options only (no app-specific options apply)
        for option_arg in &option_args {
            let parse_result = options.parse_argument(option_arg);
            assert!(parse_result == Ok(true));
        }
        if options.headless {
            return Err(
                "No app specified. Use the --help flag to see command-line usage.".to_string(),
            );
        }
        echo!(
            "No app specified, opening app picker. Use the --help flag to see command-line usage."
        );
        let (bundle_path, mut extra_options) = environment::app_picker::app_picker(options)?;
        option_args.append(&mut extra_options);
        bundle_path
    };

    // When PowerShell does tab-completion on a directory, for some reason it
    // expands it to `'..\My Bundle.app\'` and that trailing \ seems to
    // get interpreted as escaping a double quotation mark?
    #[cfg(windows)]
    if let Some(fixed) = bundle_path.to_str().and_then(|s| s.strip_suffix('"')) {
        log!("Warning: The bundle path has a trailing quotation mark! This often happens accidentally on Windows when tab-completing, because '\\\"' gets interpreted by Rust in the wrong way. Did you mean to write {:?}?", fixed);
    }

    let mut bundle_data = fs::BundleData::open_any(&bundle_path)
        .map_err(|e| format!("Could not open app bundle: {e}"))?;
    let metadata = bundle::Bundle::metadata(&mut bundle_data)?;
    if !just_info {
        let app_id = metadata["CFBundleIdentifier"].as_string().unwrap();
        options = load_options(app_id, &options, &option_args)?;
        if app_id == "pockettrend.hunterisland" && options.runtime_metrics {
            echo!("HUNTER_LAUNCH_SETTINGS {}", launch_settings(&options));
        }
    }

    let test_mode = test_profile::Mode::from_options(&options)?;
    let expansion = options.zalibas_expansion;
    let roguelike = options.hunter_roguelike;
    check_roguelike_options(&options)?;
    let original_202 = metadata["CFBundleIdentifier"].as_string() == Some("pockettrend.hunterisland")
        && metadata.get("CFBundleVersion").and_then(plist::Value::as_string) == Some("2.02")
        && matches!(bundle_data, fs::BundleData::Zip { .. });
    if expansion || options.hunter_gravestone_codes || roguelike || (original_202 && !just_info) {
        let overlay = expansion::build_localized(&bundle_path, expansion, options.hunter_gravestone_codes,
            roguelike, options.hunter_hardmode_v6, options.hunter_no_arena_cooldown)
            .map_err(|e| format!("Hunter Island mod resources: {e}"))?;
        bundle_data.set_overlay(overlay)?;
    }
    let root = paths::user_data_base_path();
    if expansion && !just_info && !roguelike {
        if let Some(copy) = options.expansion_copy_campaign {
            test_profile::initialize_expansion(&root.join(paths::SANDBOX_DIR), copy)?;
        }
    }
    let test_sandbox = if roguelike && !just_info {
        let name = if expansion {
            "pockettrend.hunterisland-roguelike-v1-expansion"
        } else {
            "pockettrend.hunterisland-roguelike-v1"
        };
        Some(root.join(paths::SANDBOX_DIR).join(name))
    } else {
        match (just_info, test_mode, expansion) {
            (false, Some(mode), _) => Some(test_profile::prepare(&bundle_path, &root, mode, expansion)?),
            (false, None, true) => Some(root.join(paths::SANDBOX_DIR).join("pockettrend.hunterisland-expansion")),
            _ => None,
        }
    };
    let (bundle, fs) = match bundle::Bundle::with_metadata(
        bundle_data,
        metadata,
        /* read_only_mode: */ false,
        test_sandbox.as_deref(),
    ) {
        Ok(bundle) => bundle,
        Err(err) => {
            return Err(format!("Application bundle error: {err}. Check that the path is to an .app directory or an .ipa file."));
        }
    };

    let app_id = bundle.bundle_identifier();
    let minimum_os_version = bundle.minimum_os_version();
    let required_device_capabilities = bundle.required_device_capabilities();
    let device_family = bundle.device_family_array();

    echo!("App bundle info:");
    echo!("- Display name: {}", bundle.display_name());
    echo!("- Version: {}", bundle.bundle_version());
    echo!("- Identifier: {}", app_id);
    if let Some(canonical_name) = bundle.canonical_bundle_name() {
        echo!("- Internal name (canonical): {}.app", canonical_name);
    } else {
        echo!("- Internal name (from FS): {}.app", bundle.bundle_name());
    }
    echo!(
        "- Minimum OS version: {}",
        minimum_os_version.unwrap_or("(not specified)")
    );
    echo!(
        "- Required device capabilities: {}",
        if !required_device_capabilities.is_empty() {
            required_device_capabilities.join(", ")
        } else {
            "(not specified)".to_string()
        }
    );
    echo!(
        "- Device family: {}",
        if !device_family.is_empty() {
            device_family
                .iter()
                .map(|x| x.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            "(not specified)".to_string()
        }
    );
    echo!();

    if let Some(version) = minimum_os_version {
        let (major, minor_etc) = version.split_once('.').unwrap();
        let minor = minor_etc
            .split_once('.')
            .map_or(minor_etc, |(minor, _etc)| minor);
        let major: u32 = major.parse().unwrap();
        let minor: u32 = minor.parse().unwrap();
        if major > 4 || (major == 4 && minor > 0) {
            echo!("Warning: app requires OS version {}. Only apps for iOS 4.0 and earlier are currently supported.", version);
        }
    }

    if required_device_capabilities.contains(&"opengles-2")
        || required_device_capabilities.contains(&"opengles-3")
    {
        echo!("Warning: app requires OpenGL ES 2.0+ support. Only OpenGL ES 1.1 is currently supported.");
    }

    if just_info {
        return Ok(());
    }

    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        Environment::new(bundle, fs, options.clone(), app_args.unwrap_or_default())
    }));
    let mut env = match res {
        Ok(ret) => match ret {
            Ok(env) => env,
            Err(e) => {
                if options.popup_errors {
                    window::show_error_messagebox(None, e.as_str());
                }
                return Err(e);
            }
        },
        Err(e) => {
            if options.popup_errors {
                let error_string = if let Some(s) = e.downcast_ref::<&str>() {
                    s
                } else if let Some(s) = e.downcast_ref::<String>() {
                    s
                } else {
                    "(non-string payload)"
                };
                window::show_error_messagebox(None, error_string);
            }
            std::panic::resume_unwind(e)
        }
    };
    if (options.scale_hack.get() >= 2 || options.hunter_hd_textures) && env.bundle.bundle_identifier() == "pockettrend.hunterisland"
    {
        frameworks::opengles::enable_crisp_text(&mut env);
    }
    if options.hunter_hd_textures && env.bundle.bundle_identifier() == "pockettrend.hunterisland" {
        let dir = paths::user_data_base_path().join("hd-monsters-animev3-x4-v1");
        match hd_textures::Cache::open(&bundle_path, dir) {
            Ok(cache) => frameworks::opengles::enable_hd_textures(&mut env, cache),
            Err(e) => { log!("Local HD textures unavailable: {e}"); }
        }
    }
    if test_mode.is_some_and(test_profile::Mode::fresh) {
        let catalog = test_profile::fresh_catalog(&bundle_path)?;
        objc::hunter_history::configure_fresh_collection(&mut env, catalog)?;
    }
    env.run();
    Ok(())
}
