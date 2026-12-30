//! Reading Aureliano files. `extends` can reach files in the folder you are in, or
//! the preset's own folder when it is somewhere else. A link that points outside
//! is refused.
use crate::Stop;
use aureliano_core::LIMITS;
use aureliano_photo::is_photo;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub struct File {
    pub name: String,
    pub text: String,
    root: PathBuf,
}

fn read(root: &Path, path: &str) -> Option<String> {
    let full = fs::canonicalize(root.join(path)).ok()?;
    let m = fs::metadata(&full).ok()?;
    if !full.starts_with(root) || !m.is_file() || m.len() > LIMITS.file_size as u64 * 4 {
        return None;
    }
    fs::read(full).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// The first bytes of a photo that can hold a manifest: all of it, up to the largest a photo
/// can be. None when it is not one.
pub fn photo(path: &str) -> Option<Vec<u8>> {
    let mut file = fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = vec![];
    file.by_ref().take(12).read_to_end(&mut bytes).ok()?;
    if !is_photo(&bytes) {
        return None;
    }
    file.take(aureliano_photo::MAX_BYTES).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

impl File {
    pub fn load(&self, path: &str) -> Option<String> {
        read(&self.root, path)
    }
}

pub fn open(path: &str) -> Result<File, Stop> {
    let real = fs::canonicalize(path).map_err(|_| Stop::Usage(format!("Cannot find {path}")))?;
    if photo(path).is_some() {
        return Err(Stop::Usage(format!(
            "{path} is a photo, not an Aureliano file. If it holds a manifest, use: aureliano reproduce {path} <the original photo>"
        )));
    }
    let here = std::env::current_dir().and_then(fs::canonicalize).unwrap_or_default();
    let root = if here.as_os_str().is_empty() || !real.starts_with(&here) {
        real.parent().unwrap_or(&here).to_path_buf()
    } else {
        here
    };
    let name = real
        .strip_prefix(&root)
        .unwrap_or(&real)
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    match read(&root, &name) {
        Some(text) => Ok(File { name, text, root }),
        None => Err(Stop::Usage(format!(
            "Cannot read {path}. It must be a file of at most {} KB.",
            LIMITS.file_size / 1024
        ))),
    }
}

/// Names and messages can come from a stranger's file: no terminal codes, and
/// nothing that turns the direction of the text around.
pub fn safe(s: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{ad}' | '\u{600}'..='\u{605}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e000}'..='\u{f8ff}' | '\u{e0000}'..='\u{10ffff}')
    };
    s.chars().filter(|c| !hidden(*c)).collect()
}
