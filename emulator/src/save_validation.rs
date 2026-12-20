// SPDX-License-Identifier: MPL-2.0
//! Validate staged guest data with the same reader as the collection importer.
//! Never initializes a game or writes to the selected profile.
use std::io::Cursor;
use std::path::Path;

fn indexed(s: &str, prefix: &str) -> bool {
    s.strip_prefix(prefix).is_some_and(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()) && v.parse::<u64>().is_ok())
}

fn validate(ipa: &Path, root: &Path) -> Result<usize, String> {
    let key = crate::preservation::save_key(ipa)?;
    let mut count = 0;
    let docs = root.join("Documents");
    let err = |e: std::io::Error| e.to_string();
    if !docs.symlink_metadata().map_err(err)?.is_dir() { return Err("Missing Documents".into()); }
    for slot in std::fs::read_dir(docs).map_err(err)? {
        let slot = slot.map_err(err)?;
        if !indexed(&slot.file_name().to_string_lossy(), "saves") { continue; }
        if !slot.file_type().map_err(err)?.is_dir() { return Err("Invalid save slot".into()); }
        for file in std::fs::read_dir(slot.path()).map_err(err)? {
            let file = file.map_err(err)?;
            if !indexed(&file.file_name().to_string_lossy(), "sv_") { continue; }
            let meta = file.metadata().map_err(err)?;
            if !file.file_type().map_err(err)?.is_file() || meta.len() == 0 || meta.len() > 64*1024*1024 {
                return Err("Invalid save file".into());
            }
            let raw = std::fs::read(file.path()).map_err(err)?;
            let bytes = crate::libc::crypto::decode_local_save(&key, &raw)?;
            let data = plist::Value::from_reader(Cursor::new(bytes)).map_err(|e| e.to_string())?;
            data.as_dictionary().and_then(|d| d.get("playerData")).and_then(plist::Value::as_dictionary)
                .and_then(|d| d.get("savedMonsters")).and_then(plist::Value::as_array)
                .ok_or("Missing saved collection")?;
            count += 1;
        }
    }
    if count == 0 { Err("No checkpoints".into()) } else { Ok(count) }
}

#[cfg(target_os = "android")]
mod android {
    use std::{ffi::c_void, path::PathBuf};
    type Handle = *mut c_void;
    extern "C" {
        fn hi_read_android_path(env: Handle, value: Handle, dest: *mut u8, capacity: i32) -> i32;
    }
    fn path(env: Handle, value: Handle) -> Option<PathBuf> {
        let mut buf = [0u8; 4096];
        // SAFETY: byte[] local refs are valid for this JNI call. The C wrapper checks capacity.
        let n = unsafe { hi_read_android_path(env, value, buf.as_mut_ptr(), buf.len() as i32) };
        let s = std::str::from_utf8(buf.get(..usize::try_from(n).ok()?)?).ok()?;
        Some(PathBuf::from(s))
    }
    #[no_mangle]
    pub extern "system" fn Java_org_touchhle_android_NativeSaveCheck_verify(
        env: Handle, _class: Handle, ipa: Handle, stage: Handle,
    ) -> u8 {
        std::panic::catch_unwind(|| {
            let Some(ipa) = path(env, ipa) else { return 0 };
            let Some(stage) = path(env, stage) else { return 0 };
            u8::from(super::validate(&ipa, &stage).is_ok())
        }).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_exact_checkpoint_names() {
        assert!(indexed("sv_27", "sv_"));
        for name in ["sv_", "sv_0.old", "sv_+1", "sv_-1", "sv_18446744073709551616"] { assert!(!indexed(name, "sv_")); }
    }

    #[test]
    fn verify_disposable_import_fixtures() {
        let Some(fixtures) = std::env::var_os("HI_QA_SAVE_COPIES") else { return };
        let ipa = std::env::var_os("HI_QA_ORIGINAL_IPA").expect("Missing reference IPA");
        let mut total = 0;
        for entry in std::fs::read_dir(&fixtures).unwrap() {
            let dir = entry.unwrap();
            if !dir.file_type().unwrap().is_dir() { continue; }
            let result = validate(Path::new(&ipa), &dir.path());
            if dir.file_name().to_string_lossy().starts_with("invalid-") {
                assert!(result.is_err());
            } else {
                total += result.unwrap_or_else(|e| panic!("Unreadable test fixture {:?}: {e}",dir.file_name()));
            }
        }
        let count = std::env::var("HI_QA_SAVE_COUNT").unwrap_or("1".to_string()).parse().unwrap();
        assert!(total >= count && total > 0);
        println!("Validated {total} staged checkpoint copies");
    }
}
