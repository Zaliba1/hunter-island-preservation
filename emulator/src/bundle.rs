/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Utilities for working with bundles. So far we are only interested in the
//! application bundle.
//!
//! Relevant Apple documentation:
//! * [Bundle Programming Guide](https://developer.apple.com/library/archive/documentation/CoreFoundation/Conceptual/CFBundles/Introduction/Introduction.html)
//!   * [Anatomy of an iOS Application Bundle](https://developer.apple.com/library/archive/documentation/CoreFoundation/Conceptual/CFBundles/BundleTypes/BundleTypes.html)
//! * [Bundle Resources](https://developer.apple.com/documentation/bundleresources?language=objc)

use crate::fs::{BundleData, Fs, GuestPath, GuestPathBuf};
use crate::image::Image;
use crate::window::DeviceFamily;
use plist::dictionary::Dictionary;
use plist::Value;
use std::io::Cursor;

#[derive(Debug)]
pub struct Bundle {
    path: GuestPathBuf,
    plist: Dictionary,
}

fn normalized(tag: &str) -> String {
    tag.trim().replace('_', "-").to_ascii_lowercase()
}

/// Preference order is significant. Look for an exact match, then the
/// language without region, before considering the next preference.
pub(crate) fn language_order(available: &[String], preferred: &[String]) -> Vec<usize> {
    let codes: Vec<_> = available.iter().map(|s| normalized(s)).collect();
    let mut order = Vec::new();
    for tag in preferred {
        let tag = normalized(tag);
        if tag.is_empty() { continue; }
        let base = tag.split('-').next().unwrap();
        for value in [tag.as_str(), base] {
            if let Some(i) = codes.iter().position(|code| code == value) {
                if !order.contains(&i) { order.push(i); }
            }
        }
    }
    if !codes.is_empty() {
        let fallback = codes.iter().position(|s| s == "en").unwrap_or(0);
        if !order.contains(&fallback) { order.push(fallback); }
    }
    order
}

#[test]
fn language_preference_matches_regional_tags_and_deduplicates_fallback() {
    let avail = ["ja", "de", "fr", "it", "es", "en"].map(String::from);
    for (i, code) in avail.iter().enumerate() {
        for tag in [code.clone(), format!("{code}-XX"), format!("{}_xx", code.to_uppercase())] {
            let order = language_order(&avail, &["zz".to_owned(),tag,code.clone()]);
            assert_eq!(order[0], i);
            assert_eq!(order.len(), if i == 5 { 1 } else { 2 });
        }
    }
    assert_eq!(language_order(&avail, &["fr-CA".into(),"it".into()]), [2,3,5]);
    assert_eq!(language_order(&avail, &["unknown".into()]), [5]);
    assert_eq!(language_order(&["fr".into(),"fr-CA".into()], &["fr_CA".into()]), [1,0]);
}

impl Bundle {
    /// See [Fs::new] for meaning of `read_only_mode`.
    pub fn new_bundle_and_fs_from_host_path(
        bundle_data: BundleData,
        read_only_mode: bool,
    ) -> Result<(Bundle, Fs), String> {
        Self::new_with_sandbox(bundle_data, read_only_mode, None)
    }
    pub(crate) fn new_with_sandbox(
        mut bundle_data: BundleData,
        read_only_mode: bool,
        sandbox: Option<&std::path::Path>,
    ) -> Result<(Bundle, Fs), String> {
        let plist = Self::metadata(&mut bundle_data)?;
        Self::with_metadata(bundle_data, plist, read_only_mode, sandbox)
    }

    // Load Info.plist before choosing the profile and building any overlays.
    // Reading metadata must not initialize a sandbox or touch a user's saves.
    pub(crate) fn metadata(bundle_data: &mut BundleData) -> Result<Dictionary, String> {
        let plist_bytes = bundle_data.read_plist()?;

        let plist = Value::from_reader(Cursor::new(plist_bytes))
            .map_err(|_| "Could not deserialize plist data".to_string())?;

        let plist = plist
            .into_dictionary()
            .ok_or_else(|| "plist root value is not a dictionary".to_string())?;

        if plist.get("CFBundleIdentifier").and_then(Value::as_string).is_none() {
            return Err("Missing bundle identifier".into());
        }
        Ok(plist)
    }

    pub(crate) fn with_metadata(
        bundle_data: BundleData,
        mut plist: Dictionary,
        read_only_mode: bool,
        sandbox: Option<&std::path::Path>,
    ) -> Result<(Bundle, Fs), String> {
        let bundle_name = format!(
            "{}.app",
            if let Some(canonical) = plist.get("CFBundleName") {
                canonical.as_string().unwrap()
            } else {
                bundle_data.bundle_name()
            }
        );
        let bundle_id = plist["CFBundleIdentifier"].as_string().unwrap();

        let (fs, guest_path) = Fs::new_with_sandbox(bundle_data, bundle_name, bundle_id, read_only_mode, sandbox);

        if plist.get("CFBundleLocalizations").and_then(Value::as_array).is_none_or(|a| a.is_empty()) {
            if let Ok(files) = fs.enumerate_with_types(&guest_path) {
                let mut tags: Vec<_> = files.filter_map(|(name, kind)| {
                    if !matches!(kind, crate::fs::FsNodeType::Directory) { return None; }
                    name.strip_suffix(".lproj").filter(|s| !s.is_empty() && *s != "Base")
                }).collect();
                tags.sort_unstable_by_key(|s| (*s != "en", *s));
                if !tags.is_empty() {
                    let values = tags.into_iter().map(|s| Value::String(s.to_owned())).collect();
                    plist.insert("CFBundleLocalizations".into(), Value::Array(values));
                }
            }
        }

        let bundle = Bundle {
            path: guest_path,
            plist,
        };

        Ok((bundle, fs))
    }

    /// Create a fake bundle (see [crate::Environment::new_without_app]).
    pub fn new_fake_bundle() -> Bundle {
        Bundle {
            path: GuestPathBuf::from(String::new()),
            plist: Dictionary::new(),
        }
    }

    /// Framework probes can exercise APIs that inspect the app identifier
    /// without loading an application or using its sandbox directory.
    pub(crate) fn new_fake_bundle_with_identifier(identifier: &str) -> Bundle {
        let mut bundle = Self::new_fake_bundle();
        bundle.plist.insert(
            "CFBundleIdentifier".into(),
            Value::String(identifier.into()),
        );
        bundle
    }

    pub fn bundle_path(&self) -> &GuestPath {
        &self.path
    }

    pub fn bundle_identifier(&self) -> &str {
        self.plist["CFBundleIdentifier"].as_string().unwrap()
    }

    pub(crate) fn is_hunter_island(&self) -> bool {
        self.plist.get("CFBundleIdentifier").and_then(Value::as_string)
            == Some("pockettrend.hunterisland")
    }

    pub fn bundle_version(&self) -> &str {
        self.plist["CFBundleVersion"].as_string().unwrap()
    }

    pub fn bundle_localizations(&self) -> &[Value] {
        static EMPTY_VAL: Vec<Value> = Vec::new();
        self.plist
            .get("CFBundleLocalizations")
            .and_then(|v| v.as_array())
            .unwrap_or(&EMPTY_VAL)
    }

    /// Canonical name for the bundle according to Info.plist
    pub fn canonical_bundle_name(&self) -> Option<&str> {
        self.plist
            .get("CFBundleName")
            .map(|name| name.as_string().unwrap())
    }

    /// Name for the bundle, either the canonical name or, if there isn't one,
    /// the name this bundle has in the filesystem.
    pub fn bundle_name(&self) -> &str {
        self.path.file_name().unwrap().strip_suffix(".app").unwrap()
    }

    pub fn display_name(&self) -> &str {
        if let Some(display_name) = self.plist.get("CFBundleDisplayName") {
            display_name.as_string().unwrap()
        } else {
            ""
        }
    }

    pub fn minimum_os_version(&self) -> Option<&str> {
        self.plist
            .get("MinimumOSVersion")
            .map(|v| v.as_string().unwrap())
    }

    pub fn required_device_capabilities(&self) -> Vec<&str> {
        self.plist
            .get("UIRequiredDeviceCapabilities")
            .map(|v| {
                if let Some(dict) = v.as_dictionary() {
                    // TODO: support undesired capabilities
                    assert!(dict.values().all(|x| x.as_boolean().unwrap()));
                    dict.keys().map(|o| o.as_str()).collect()
                } else {
                    v.as_array()
                        .unwrap()
                        .iter()
                        .map(|o| o.as_string().unwrap())
                        .collect()
                }
            })
            .unwrap_or_default()
    }

    pub fn executable_path(&self) -> GuestPathBuf {
        // FIXME: Is this key optional? All iPhone apps seem to have it.
        self.path
            .join(self.plist["CFBundleExecutable"].as_string().unwrap())
    }

    pub fn launch_image_path(&self) -> GuestPathBuf {
        if let Some(base_name) = self.plist.get("UILaunchImageFile") {
            self.path
                .join(format!("{}.png", base_name.as_string().unwrap()))
        } else {
            self.path.join("Default.png") // not guaranteed to exist!
        }
    }

    pub fn status_bar_hidden(&self) -> bool {
        self.plist
            .get("UIStatusBarHidden")
            .and_then(|v| v.as_boolean())
            .unwrap_or(false)
    }

    fn find_icon(icon_files: &[plist::Value]) -> Option<&plist::Value> {
        ["Icon", "Icon-72"]
            .iter()
            .find_map(|icon| {
                icon_files.iter().find(|found_icon| {
                    found_icon
                        .as_string()
                        .is_some_and(|s| s.trim_end_matches(".png") == *icon)
                })
            })
            .or_else(|| icon_files.first())
    }

    fn icon_path(&self) -> Option<GuestPathBuf> {
        // TODO: Fix this to what an actual iOS device does,
        // including Retina icons and such when we get there.
        // Reference: https://developer.apple.com/library/archive/qa/qa1686/_index.html
        // We check for the icon in the following order:
        // 1. CFBundleIconFile,
        // 2. CFBundleIconFiles for Icon, Icon-72,
        // 3. First in CFBundleIconFiles,
        // (Icon.png / icon.png failsafe is handled in load_icon(),
        // since it needs filesystem access.)
        if let Some(filename) = self.plist.get("CFBundleIconFile").or_else(|| {
            self.plist
                .get("CFBundleIconFiles")
                .and_then(|v| v.as_array())
                .and_then(|a| Self::find_icon(a))
        }) {
            if filename
                .as_string()
                .unwrap()
                .to_lowercase()
                .ends_with(".png")
            {
                Some(self.path.join(filename.as_string().unwrap()))
            } else {
                let filename_with_extension = format!("{}.png", filename.as_string().unwrap());
                Some(self.path.join(filename_with_extension))
            }
        } else {
            None
        }
    }

    /// Load icon and round off its corners (and add sheen if needed) for
    /// display.
    pub fn load_icon(&self, fs: &Fs) -> Result<Image, String> {
        let bytes = if let Some(path) = self.icon_path() {
            fs.read(path)
                .map_err(|_| "Could not read icon file".to_string())?
        } else {
            // No explicit icon was specified in the plist; fall back to
            // checking the filesystem directly for Icon.png, then icon.png.
            fs.read(self.path.join("Icon.png"))
                .or_else(|_| fs.read(self.path.join("icon.png")))
                .map_err(|_| "Could not find app icon (Icon.png or icon.png)".to_string())?
        };
        let mut image =
            Image::from_bytes(&bytes).map_err(|e| format!("Could not parse icon image: {e}"))?;
        // UIPrerenderedIcon is used to avoid iOS applying a sheen effect,
        // should be boolean, but some apps use a string, so we check both.
        // See https://developer.apple.com/library/archive/qa/qa1614/_index.html
        // Default if it does not exist is NO/false.
        let add_sheen = !self
            .plist
            .get("UIPrerenderedIcon")
            .and_then(|v| v.as_boolean().or(v.as_string().map(|s| s == "YES")))
            .unwrap_or(false);
        // iPhone OS icons are 57px by 57px and the OS always applies a
        // 10px radius rounded corner (see e.g. documentation of
        // UIPrerenderedIcon). If the icon is larger for some reason,
        // let's scale to match.
        let corner_radius = (10.0 / 57.0) * (image.dimensions().0 as f32);
        image.round_corners(corner_radius, /* four_corners: */ true, add_sheen);
        Ok(image)
    }

    pub fn main_nib_filename(&self, device_family: Option<DeviceFamily>) -> Option<&str> {
        // TODO: extend this logic for all device-specific keys
        if let Some(device_family) = device_family {
            if device_family == DeviceFamily::iPad && self.plist.get("NSMainNibFile~ipad").is_some()
            {
                return self
                    .plist
                    .get("NSMainNibFile~ipad")
                    .map(|v| v.as_string().unwrap());
            }
        }
        self.plist
            .get("NSMainNibFile")
            .map(|v| v.as_string().unwrap())
    }

    pub fn supported_interface_orientations(&self) -> Vec<&str> {
        // UIInterfaceOrientation (iPhone OS 2.0) is a single string
        // (or a comma separated list of strings).
        // UISupportedInterfaceOrientations (iOS 3.2) is an array of strings and
        // takes precedence.
        self.plist
            .get("UISupportedInterfaceOrientations")
            .map(|v| {
                v.as_array()
                    .unwrap()
                    .iter()
                    .map(|o| o.as_string().unwrap())
                    .collect()
            })
            .unwrap_or_else(|| {
                if let Some(v) = self
                    .plist
                    .get("UIInterfaceOrientation") {
                    let str = v.as_string().unwrap();
                    if str.contains(',') {
                        log!("UIInterfaceOrientation is a comma separated list of strings ({}), splitting!", str);
                    }
                    str.split(',').collect()
                } else {
                    vec!["UIInterfaceOrientationPortrait"]
                }
            })
    }

    pub fn device_family_array(&self) -> Vec<DeviceFamily> {
        self.plist
            .get("UIDeviceFamily")
            .map(|v| {
                v.as_array()
                    .unwrap()
                    .iter()
                    .map(|o| {
                        DeviceFamily::try_from(match o {
                            Value::Integer(i) => i.as_unsigned().unwrap(),
                            Value::String(s) => s.parse().unwrap(),
                            _ => unreachable!(),
                        })
                        .unwrap()
                    })
                    .collect()
            })
            .unwrap_or_else(|| vec![DeviceFamily::iPhone])
    }
}
