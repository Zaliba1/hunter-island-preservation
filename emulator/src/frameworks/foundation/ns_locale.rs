/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! `NSLocale`.

use super::{ns_array, ns_string};
use crate::dyld::{ConstantExports, HostConstant};
use crate::frameworks::core_foundation::cf_locale::{
    kCFLocaleCountryCode, kCFLocaleIdentifier, kCFLocaleLanguageCode,
};
use crate::objc::{
    id, msg, nil, objc_classes, release, retain, ClassExports, HostObject, NSZonePtr,
};
use crate::window::{get_preferred_country_codes, get_preferred_language_codes};
use crate::Environment;

const NSLocaleCountryCode: &str = "NSLocaleCountryCode";
const NSLocaleLanguageCode: &str = "NSLocaleLanguageCode";
const NSLocaleIdentifier: &str = "NSLocaleIdentifier";

pub const CONSTANTS: ConstantExports = &[
    (
        "_NSLocaleCountryCode",
        HostConstant::NSString(NSLocaleCountryCode),
    ),
    (
        "_NSLocaleLanguageCode",
        HostConstant::NSString(NSLocaleLanguageCode),
    ),
    (
        "_NSLocaleIdentifier",
        HostConstant::NSString(NSLocaleIdentifier),
    ),
];

#[derive(Default)]
pub struct State {
    current_locale: Option<id>,
    system_locale: Option<id>,
    preferred_languages: Option<id>,
}
impl State {
    fn get(env: &mut Environment) -> &mut State {
        &mut env.framework_state.foundation.ns_locale
    }
}

/// Use `msg_class![env; NSLocale preferredLanguages]` rather than calling this
/// directly, because it may be slow and there is no caching.
fn requested_languages(env: &mut Environment) -> Vec<String> {
    let options = env.options.as_ref();
    if let Some(ref preferred_languages) = options.preferred_languages {
        log!("The app requested your preferred languages. {:?} will be reported based on your --preferred-languages= option.", preferred_languages);
        return preferred_languages.clone();
    }

    // Foundation is also usable without a UI/SDL parent stack.
    let languages = if env.window.is_none() {
        vec!["en".to_owned()]
    } else {
        get_preferred_language_codes(env)
    };
    if languages.is_empty() {
        let lang = "en".to_string();
        log!("The app requested your preferred languages. No information could be retrieved, so {:?} (English) will be reported.", lang);
        vec![lang]
    } else {
        log!("The app requested your preferred languages. {:?} will be reported based on your system language preferences.", languages);
        languages
    }
}

fn get_preferred_languages(env: &mut Environment) -> Vec<String> {
    let languages = requested_languages(env);
    let mut result = Vec::new();
    for language in languages {
        let tag = language.trim();
        if tag.is_empty() { continue; }
        // Some games use the first entry directly, before consulting NSBundle.
        // Keep regional preferences intact for exact resource matches.
        if env.bundle.is_hunter_island() {
            let (language, _, canonical) = locale_parts(tag);
            if matches!(language.as_str(), "en" | "de" | "fr" | "es" | "it" | "ja") {
                result.push(canonical.replace('_', "-"));
            }
        } else {
            result.push(tag.to_owned());
        }
    }
    if result.is_empty() { result.push("en".to_owned()); }
    result
}

fn get_preferred_countries(env: &mut Environment) -> Vec<String> {
    let countries = if env.window.is_none() {
        vec!["US".to_owned()]
    } else {
        get_preferred_country_codes(env)
    };
    if countries.is_empty() {
        let country = "US".to_string();
        log!("The app requested your current locale. No country information could be retrieved, so {:?} will be reported.", country);
        vec![country]
    } else {
        log!("The app requested your current locale. {:?} will be reported based on your system region settings.", countries);
        countries
    }
}

/// Extract the language and optional region, never assuming the input consists
/// of exactly two bytes. Preserve script subtags in the locale identifier.
pub(crate) fn locale_parts(tag: &str) -> (String, Option<String>, String) {
    let mut parts = tag.trim().split(['-', '_']);
    let language = parts.next().unwrap_or("").to_ascii_lowercase();
    let mut identifier = language.clone();
    let mut country = None;
    for part in parts.filter(|s| !s.is_empty()) {
        let mut subtag = part.to_owned();
        if country.is_none() && ((part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic()))
            || (part.len() == 3 && part.bytes().all(|b| b.is_ascii_digit())))
        {
            subtag.make_ascii_uppercase();
            country = Some(subtag.clone());
        } else if part.len() == 4 && part.bytes().all(|b| b.is_ascii_alphabetic()) {
            subtag.make_ascii_lowercase();
            subtag[..1].make_ascii_uppercase();
        }
        identifier.push('_');
        identifier.push_str(&subtag);
    }
    (language, country, identifier)
}

#[test]
fn language_and_country_are_separate_for_regional_identifiers() {
    for (tag, lang, region, canonical) in [
        ("de-DE", "de", Some("DE"), "de_DE"),
        ("DE_de", "de", Some("DE"), "de_DE"),
        ("ja-JP", "ja", Some("JP"), "ja_JP"),
        ("en", "en", None, "en"),
        ("es-419", "es", Some("419"), "es_419"),
        ("zh-hant-tw", "zh", Some("TW"), "zh_Hant_TW"),
        ("", "", None, ""),
    ] {
        assert_eq!(locale_parts(tag), (lang.into(), region.map(str::to_owned), canonical.into()));
    }
}

#[test]
fn game_preference_skips_unknown_tags_and_exposes_a_valid_locale() {
    use crate::objc::msg_class;
    let mut env = Environment::new_without_app(
        crate::options::Options {
            headless: true,
            preferred_languages: Some(vec!["zz-ZZ".into(), " DE_de ".into(), "it".into()]),
            ..Default::default()
        },
        crate::image::Image::from_pixel_vec(vec![0; 4], (1, 1)),
    ).unwrap();
    assert_eq!(get_preferred_languages(&mut env), ["zz-ZZ", "DE_de", "it"]);
    *env.bundle = crate::bundle::Bundle::new_fake_bundle_with_identifier("pockettrend.hunterisland");
    let env = &mut env;
    assert_eq!(get_preferred_languages(env), ["de-DE", "it"]);
    let pool: id = msg_class![env; NSAutoreleasePool new];
    let locale: id = msg_class![env; NSLocale currentLocale];
    let name: id = msg![env; locale localeIdentifier];
    assert_eq!(ns_string::to_rust_string(env, name), "de_DE");
    let tag = ns_string::from_rust_string(env, "ja-JP".to_owned());
    let other: id = msg_class![env; NSLocale alloc];
    let other: id = msg![env; other initWithLocaleIdentifier:tag];
    release(env, tag);
    for (key, expected) in [(NSLocaleCountryCode, "JP"), (NSLocaleLanguageCode, "ja"),
                            (NSLocaleIdentifier, "ja_JP")] {
        let key = ns_string::get_static_str(env, key);
        let value: id = msg![env; other objectForKey:key];
        assert_eq!(ns_string::to_rust_string(env, value), expected);
    }
    release(env, other);
    release(env, pool);
}

struct NSLocaleHostObject {
    /// `NSString *`
    country_code: id,
    /// `NSString *`
    language_code: id,
    identifier: id,
}
impl HostObject for NSLocaleHostObject {}

impl NSLocaleHostObject {
    fn from_tag(env: &mut Environment, tag: &str, current: bool) -> Self {
        let (language, mut country, mut identifier) = locale_parts(tag);
        if current && country.is_none() {
            country = get_preferred_countries(env).into_iter().next();
            if let Some(region) = &country {
                identifier.push('_');
                identifier.push_str(region);
            }
        }
        Self {
            country_code: country.map_or(nil, |s| ns_string::from_rust_string(env, s)),
            language_code: ns_string::from_rust_string(env, language),
            identifier: ns_string::from_rust_string(env, identifier),
        }
    }
}

pub const CLASSES: ClassExports = objc_classes! {

(env, this, _cmd);

@implementation NSLocale: NSObject

+ (id)allocWithZone:(NSZonePtr)_zone {
    let host_object = Box::new(NSLocaleHostObject {
        country_code: nil,
        language_code: nil,
        identifier: nil,
    });
    env.objc.alloc_object(this, host_object, &mut env.mem)
}

// The documentation isn't clear about what the format of the strings should be,
// but Super Monkey Ball does `isEqualToString:` against "fr", "es", "de", "it"
// and "ja", and its locale detection works properly, so presumably they do not
// usually have region suffixes.
+ (id)preferredLanguages {
    if let Some(existing) = State::get(env).preferred_languages {
        existing
    } else {
        let langs = get_preferred_languages(env);
        let lang_ns_strings = langs.into_iter().map(|lang| ns_string::from_rust_string(env, lang)).collect();
        let new = ns_array::from_vec(env, lang_ns_strings);
        State::get(env).preferred_languages = Some(new);
        new
    }
}

+ (id)currentLocale {
    if let Some(locale) = State::get(env).current_locale {
        locale
    } else {
        let languages = get_preferred_languages(env);
        let host_object = NSLocaleHostObject::from_tag(env, &languages[0], true);
        let new_locale = env.objc.alloc_object(
            this,
            Box::new(host_object),
            &mut env.mem
        );
        State::get(env).current_locale = Some(new_locale);
        new_locale
    }
}
+ (id)autoupdatingCurrentLocale {
    // TODO: autoupdating part
    msg![env; this currentLocale]
}

+ (id)systemLocale {
    if let Some(locale) = State::get(env).system_locale {
        locale
    } else {
        let host_object = NSLocaleHostObject {
            // Was confirmed on the iOS Simulator
            country_code: nil,
            language_code: nil,
            identifier: nil,
        };
        let new_locale = env.objc.alloc_object(
            this,
            Box::new(host_object),
            &mut env.mem
        );
        State::get(env).system_locale = Some(new_locale);
        new_locale
    }
}

// TODO: constructors, more accessors

- (id)initWithLocaleIdentifier:(id)string { // NSString *
    let str = ns_string::to_rust_string(env, string).into_owned();
    log_dbg!("[(NSLocale *){:?} initWithLocaleIdentifier:'{}']", this, str);
    let locale = NSLocaleHostObject::from_tag(env, &str, false);
    let previous = std::mem::replace(env.objc.borrow_mut::<NSLocaleHostObject>(this), locale);
    release(env, previous.country_code);
    release(env, previous.language_code);
    release(env, previous.identifier);
    this
}

- (())dealloc {
    let &NSLocaleHostObject { country_code, language_code, identifier } = env.objc.borrow::<NSLocaleHostObject>(this);
    release(env, country_code);
    release(env, language_code);
    release(env, identifier);
    env.objc.dealloc_object(this, &mut env.mem)
}

// NSCopying implementation
- (id)copyWithZone:(NSZonePtr)_zone {
    retain(env, this)
}

- (id)localeIdentifier {
    let locale_id_key = ns_string::get_static_str(env, NSLocaleIdentifier);
    msg![env; this objectForKey:locale_id_key]
}

- (id)objectForKey:(id)key {
    let key_str: &str = &ns_string::to_rust_string(env, key);
    match key_str {
        // Note: this is not the cleanest separation between NS and CF parts
        // But it does work on the iOS Simulator
        // TODO: Define NSLocaleCountryCode _as_ kCFLocaleCountryCode
        NSLocaleCountryCode | kCFLocaleCountryCode => {
            let &NSLocaleHostObject { country_code, .. } = env.objc.borrow(this);
            country_code
        },
        // TODO: Define NSLocaleIdentifier _as_ kCFLocaleIdentifier
        NSLocaleIdentifier | kCFLocaleIdentifier => {
            env.objc.borrow::<NSLocaleHostObject>(this).identifier
        },
        NSLocaleLanguageCode | kCFLocaleLanguageCode => {
            let &NSLocaleHostObject { language_code, .. } = env.objc.borrow(this);
            language_code
        },
        _ => unimplemented!()
    }
}

@end

};
