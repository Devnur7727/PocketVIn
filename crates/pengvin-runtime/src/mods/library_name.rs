//! What a native mod's library is called on this system, and, on Windows, whether a `.dll` is one of
//! ours. A mods folder on Windows may hold plugins made for the Windows PC release: loading one runs
//! its `DllMain`, so a loose `.dll` is only taken when it exports a PengVIn entry point. That is read
//! from the file; nothing is loaded.

/// The extension of a native mod library.
pub const EXT: &str = if cfg!(windows) { "dll" } else { "so" };
/// [`EXT`] with its dot.
pub const SUFFIX: &str = if cfg!(windows) { ".dll" } else { ".so" };
/// The suffix of a loose library that is switched off.
pub const DISABLED_SUFFIX: &str = if cfg!(windows) { ".dll.disabled" } else { ".so.disabled" };

/// `name` as this system builds it: catalogs and manifests are written for Linux and name `.so`.
pub fn platform_name(name: &str) -> String {
    match name.strip_suffix(".so") {
        Some(stem) if cfg!(windows) => format!("{stem}.dll"),
        _ => name.to_owned(),
    }
}

/// The entry points the loader knows.
#[cfg(windows)]
const ENTRIES: [&str; 4] = ["pengvin_mod_entry", "pengvin_mod_v2", "pengvin_mod_v1", "villain_wear_addon_v1"];

/// The names the x86-64 DLL at `path` exports; `None` when it is not one.
#[cfg(windows)]
pub fn exports(path: &std::path::Path) -> Option<Vec<String>> {
    use object::read::pe::PeFile64;
    use object::{Architecture, Object, ReadCache};

    const MOST_BYTES: u64 = 256 << 20;
    let file = std::fs::File::open(path).ok()?;
    let info = file.metadata().ok()?;
    if !info.is_file() || info.len() > MOST_BYTES {
        return None;
    }
    let bytes = ReadCache::new(file);
    let pe = PeFile64::parse(&bytes).ok()?;
    if pe.architecture() != Architecture::X86_64 {
        return None;
    }
    Some(pe.exports().ok()?.flatten()
        .filter_map(|e| match e.name() {
            object::read::NameOrOrdinal::Name(name) => Some(String::from_utf8_lossy(name).into_owned()),
            _ => None,
        }).collect())
}

/// Whether the file at `path` can be a mod: on Linux its name says so.
pub fn is_mod(path: &std::path::Path) -> bool {
    #[cfg(windows)]
    {
        exports(path).is_some_and(|names| names.iter().any(|name| ENTRIES.contains(&name.as_str())))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        true
    }
}
