//! Native credential storage for the desktop profile. No fallback on keychain errors.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
pub type Result<T> = std::result::Result<T, &'static str>;
pub const PROVIDERS: [&str; 2] = ["openai", "openrouter"];
pub fn profile() -> Option<PathBuf> {
    std::env::var_os("NEXUS_DESKTOP_PROFILE").map(PathBuf::from)
}
pub fn valid(value: &str) -> bool {
    (1..=2048).contains(&value.len()) && value.bytes().all(|b| (33..=126).contains(&b))
}
pub trait Store {
    fn get(&self, id: &str) -> Result<Option<String>>;
    fn put(&self, id: &str, key: Option<&str>) -> Result<()>;
}
pub struct Native(pub PathBuf);
impl Native {
    fn name(&self, id: &str) -> Result<String> {
        if !PROVIDERS.contains(&id) || !self.0.is_absolute() {
            return Err("invalid");
        }
        Ok(format!(
            "Nexus Echo/{id}/{:x}",
            Sha256::digest(self.0.as_os_str().as_encoded_bytes())
        ))
    }
}
pub fn key(id: &str) -> Option<String> {
    Native(profile()?)
        .get(id)
        .ok()
        .flatten()
        .filter(|s| valid(s))
}

#[cfg(target_os = "macos")]
impl Store for Native {
    fn get(&self, id: &str) -> Result<Option<String>> {
        match security_framework::passwords::get_generic_password(
            "local.nexusecho.ai.v1",
            &self.name(id)?,
        ) {
            Ok(data) => String::from_utf8(data).map(Some).map_err(|_| "storage"),
            Err(e) if e.code() == -25300 => Ok(None),
            Err(_) => Err("storage"),
        }
    }
    fn put(&self, id: &str, key: Option<&str>) -> Result<()> {
        use security_framework::passwords::*;
        let name = self.name(id)?;
        let service = "local.nexusecho.ai.v1";
        match key {
            Some(value) => {
                set_generic_password(service, &name, value.as_bytes()).map_err(|_| "storage")
            }
            None => match delete_generic_password(service, &name) {
                Ok(()) => Ok(()),
                Err(e) if e.code() == -25300 => Ok(()),
                Err(_) => Err("storage"),
            },
        }
    }
}
#[cfg(windows)]
mod windows_store {
    use super::*;
    use windows_sys::Win32::{
        Foundation::{ERROR_NOT_FOUND, GetLastError},
        Security::Credentials::*,
    };
    impl Store for Native {
        fn get(&self, id: &str) -> Result<Option<String>> {
            let name: Vec<_> = self.name(id)?.encode_utf16().chain([0]).collect();
            let mut entry = std::ptr::null_mut();
            // SAFETY: CredReadW owns the returned allocation until CredFree. Copy before freeing.
            unsafe {
                if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut entry) == 0 {
                    return if GetLastError() == ERROR_NOT_FOUND {
                        Ok(None)
                    } else {
                        Err("storage")
                    };
                }
                let size = (*entry).CredentialBlobSize as usize;
                let ptr = (*entry).CredentialBlob;
                let bytes = if size > 0 && !ptr.is_null() {
                    std::slice::from_raw_parts(ptr, size).to_vec()
                } else {
                    vec![]
                };
                CredFree(entry.cast());
                String::from_utf8(bytes).map(Some).map_err(|_| "storage")
            }
        }
        fn put(&self, id: &str, key: Option<&str>) -> Result<()> {
            let mut name: Vec<_> = self.name(id)?.encode_utf16().chain([0]).collect();
            // SAFETY: both buffers remain live through the synchronous call.
            unsafe {
                if let Some(key) = key {
                    let mut bytes = key.as_bytes().to_vec();
                    let entry = CREDENTIALW {
                        Type: CRED_TYPE_GENERIC,
                        TargetName: name.as_mut_ptr(),
                        Persist: CRED_PERSIST_LOCAL_MACHINE,
                        CredentialBlobSize: bytes.len() as u32,
                        CredentialBlob: bytes.as_mut_ptr(),
                        ..Default::default()
                    };
                    if CredWriteW(&entry, 0) == 0 {
                        return Err("storage");
                    }
                } else if CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) == 0
                    && GetLastError() != ERROR_NOT_FOUND
                {
                    return Err("storage");
                }
            }
            Ok(())
        }
    }
}
#[cfg(not(any(windows, target_os = "macos")))]
impl Store for Native {
    fn get(&self, _: &str) -> Result<Option<String>> {
        Err("storage")
    }
    fn put(&self, _: &str, _: Option<&str>) -> Result<()> {
        Err("storage")
    }
}

pub fn legacy(root: &Path) -> Result<Value> {
    let path = root.join(".env.credentials");
    match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(serde_json::json!({})),
        Ok(meta) if meta.is_file() && meta.len() <= 65536 => {}
        _ => return Err("legacy"),
    }
    serde_json::from_slice::<Value>(&std::fs::read(path).map_err(|_| "legacy")?)
        .ok()
        .filter(Value::is_object)
        .ok_or("legacy")
}
// Explicit migration only. Preserve other providers and never overwrite a different key.
pub fn migrate(store: &impl Store, root: &Path, id: &str) -> Result<()> {
    if !PROVIDERS.contains(&id) {
        return Err("invalid");
    }
    let mut data = legacy(root)?;
    let Some(value) = data[id].as_str().filter(|s| valid(s)) else {
        return Err("legacy");
    };
    match store.get(id)? {
        Some(existing) if existing != value => return Err("conflict"),
        None => store.put(id, Some(value))?,
        _ => (),
    }
    if store.get(id)?.as_deref() != Some(value) {
        return Err("storage");
    }
    if legacy(root)? != data {
        return Err("conflict");
    }
    data.as_object_mut().unwrap().remove(id);
    let mut temp = tempfile::NamedTempFile::new_in(root).map_err(|_| "legacy")?;
    serde_json::to_writer(temp.as_file_mut(), &data).map_err(|_| "legacy")?;
    temp.as_file().sync_all().map_err(|_| "legacy")?;
    temp.persist(root.join(".env.credentials"))
        .map_err(|_| "legacy")?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Fake(std::cell::RefCell<Option<String>>, bool);
    impl Store for Fake {
        fn get(&self, _: &str) -> Result<Option<String>> {
            Ok(self.0.borrow().clone())
        }
        fn put(&self, _: &str, v: Option<&str>) -> Result<()> {
            if !self.1 {
                self.0.replace(v.map(String::from));
            }
            Ok(())
        }
    }
    #[test]
    fn verified_per_provider_migration() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join(".env.credentials");
        let input = r#"{"openai":"fake","openrouter":"other","unrelated":true}"#;
        std::fs::write(&path, input).unwrap();
        assert_eq!(
            migrate(&Fake(Default::default(), true), root, "openai"),
            Err("storage")
        );
        let vault = Fake::default();
        vault.put("openai", Some("new")).unwrap();
        assert_eq!(migrate(&vault, root, "openai"), Err("conflict"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), input);
        vault.put("openai", None).unwrap();
        migrate(&vault, root, "openai").unwrap();
        assert_eq!(vault.get("openai").unwrap().as_deref(), Some("fake"));
        assert_eq!(
            legacy(root).unwrap(),
            serde_json::json!({"openrouter":"other","unrelated":true})
        );
    }
}
