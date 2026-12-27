//! Gives a build a number made from its own source, for a build script: devices that play one
//! game together (gfg-net) must run the very same one, or it drifts apart between them.

use std::path::Path;

fn sources(dir: &Path, out: &mut Vec<(String, Vec<u8>)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, out);
            continue;
        }
        // What a desktop leaves in a folder is no part of the game.
        let hidden = entry.file_name().to_string_lossy().starts_with('.');
        if let (false, Ok(text)) = (hidden, std::fs::read(&path)) {
            out.push((path.to_string_lossy().replace('\\', "/"), text));
        }
    }
}

/// A number for everything in these folders, levels as well as Rust: another one whenever a line of
/// it changes. Hidden files do not count.
pub fn of(dirs: &[&str]) -> u32 {
    let mut all = Vec::new();
    for dir in dirs {
        sources(Path::new(dir), &mut all);
    }
    all.sort();
    // FNV-1a. A checkout on Windows may have other line ends.
    let bytes = all
        .iter()
        .flat_map(|(name, text)| name.bytes().chain(text.iter().copied()));
    bytes.filter(|b| *b != b'\r').fold(0x811c_9dc5, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// From a build script: the crate finds the number of `dirs` in the variable `name`, and is built
/// again when it changes. Name every folder whose sums the game is made by, the physics too.
pub fn give(name: &str, dirs: &[&str]) {
    for dir in dirs {
        println!("cargo:rerun-if-changed={dir}");
    }
    println!("cargo:rustc-env={name}={}", of(dirs));
}

/// Reads what `give` gave, from `env!`.
pub const fn read(number: &str) -> u32 {
    let (bytes, mut i, mut out) = (number.as_bytes(), 0, 0u32);
    while i < bytes.len() {
        out = out * 10 + (bytes[i] - b'0') as u32;
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_counts_but_hidden_ones() {
        assert_eq!(of(&["src"]), of(&["src"]));
        assert_ne!(of(&["src"]), of(&["no such folder"]));
        assert_eq!(of(&[]), 0x811c_9dc5);
        let here = std::env::temp_dir().join(format!("gfg-stamp-{}", std::process::id()));
        let dir = here.to_str().unwrap();
        let after = |name: &str| {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(here.join(name), "x").unwrap();
            of(&[dir])
        };
        let one = after("a.level");
        assert_eq!(after(".left"), one);
        assert_ne!(after("b.level"), one);
        std::fs::remove_dir_all(here).unwrap();
        assert_eq!(read("4294967295"), u32::MAX);
        assert_eq!(read(&of(&["src"]).to_string()), of(&["src"]));
    }
}
