//! Palettes Spotifast+ adds to the ones every app shares.
//!
//! They are installed the way fastframe's own are: written into the themes
//! folder the first time, as ordinary palette files people can read, change or
//! delete. From then on they are the user's: never rewritten, and a deleted
//! one stays deleted. One added in a later version is installed once.

use std::collections::BTreeSet;
use std::io;
use std::path::Path;

/// The file in the themes folder that lists the palettes already installed
/// from here, one filename per line.
pub const INSTALLED: &str = ".installed-spotifast-plus-palettes";

/// Every palette: its filename and its JSON.
pub const FILES: &[(&str, &str)] = &[
    (
        "Gruvbox Dark.json",
        r##"{
  "base": "dark",
  "colors": {
    "window": "#282828",
    "panel": "#2c2a29",
    "surface": "#3c3836",
    "surface_hover": "#45403d",
    "surface_active": "#504945",
    "outline": "#504945",
    "text": "#ebdbb2",
    "secondary": "#bdae93",
    "dim": "#a89984",
    "accent": "#fabd2f",
    "accent_hover": "#fcca55",
    "on_accent": "#282828",
    "danger": "#fb4934",
    "warning": "#fe8019"
  }
}
"##,
    ),
    (
        "Gruvbox Light.json",
        r##"{
  "base": "light",
  "colors": {
    "window": "#fbf1c7",
    "panel": "#f2e5bc",
    "surface": "#ebdbb2",
    "surface_hover": "#e0cfa5",
    "surface_active": "#d5c4a1",
    "outline": "#d5c4a1",
    "text": "#3c3836",
    "secondary": "#665c54",
    "dim": "#7c6f64",
    "accent": "#af3a03",
    "accent_hover": "#d65d0e",
    "on_accent": "#fbf1c7",
    "danger": "#9d0006",
    "warning": "#b57614"
  }
}
"##,
    ),
    (
        "Solarized Dark.json",
        r##"{
  "base": "dark",
  "colors": {
    "window": "#002b36",
    "panel": "#06303b",
    "surface": "#0b3c49",
    "surface_hover": "#124957",
    "surface_active": "#1a5566",
    "outline": "#18505e",
    "text": "#93a1a1",
    "secondary": "#839496",
    "dim": "#657b83",
    "accent": "#268bd2",
    "accent_hover": "#3b9be0",
    "on_accent": "#002b36",
    "danger": "#dc322f",
    "warning": "#b58900"
  }
}
"##,
    ),
    (
        "Solarized Light.json",
        r##"{
  "base": "light",
  "colors": {
    "window": "#fdf6e3",
    "panel": "#eee8d5",
    "surface": "#e8e1cb",
    "surface_hover": "#ddd6c1",
    "surface_active": "#d3cbb4",
    "outline": "#d3cbb4",
    "text": "#073642",
    "secondary": "#586e75",
    "dim": "#657b83",
    "accent": "#268bd2",
    "accent_hover": "#1a77ba",
    "on_accent": "#fdf6e3",
    "danger": "#dc322f",
    "warning": "#b58900"
  }
}
"##,
    ),
    (
        "One Dark.json",
        r##"{
  "base": "dark",
  "colors": {
    "window": "#282c34",
    "panel": "#2c313a",
    "surface": "#333842",
    "surface_hover": "#3a404b",
    "surface_active": "#434a57",
    "outline": "#3e4451",
    "text": "#abb2bf",
    "secondary": "#8f96a3",
    "dim": "#7f848e",
    "accent": "#61afef",
    "accent_hover": "#75baf2",
    "on_accent": "#282c34",
    "danger": "#e06c75",
    "warning": "#e5c07b"
  }
}
"##,
    ),
    (
        "Everforest.json",
        r##"{
  "base": "dark",
  "colors": {
    "window": "#2d353b",
    "panel": "#333c43",
    "surface": "#3a464c",
    "surface_hover": "#434f55",
    "surface_active": "#4b565c",
    "outline": "#475258",
    "text": "#d3c6aa",
    "secondary": "#9da9a0",
    "dim": "#859289",
    "accent": "#a7c080",
    "accent_hover": "#b5cc8f",
    "on_accent": "#2d353b",
    "danger": "#e67e80",
    "warning": "#dbbc7f"
  }
}
"##,
    ),
    (
        "Ayu Mirage.json",
        r##"{
  "base": "dark",
  "colors": {
    "window": "#1f2430",
    "panel": "#242936",
    "surface": "#2a3040",
    "surface_hover": "#323a4c",
    "surface_active": "#3a4458",
    "outline": "#333a4d",
    "text": "#cccac2",
    "secondary": "#a4a8b4",
    "dim": "#707a8c",
    "accent": "#ffcc66",
    "accent_hover": "#ffd47f",
    "on_accent": "#1f2430",
    "danger": "#f28779",
    "warning": "#ffa759"
  }
}
"##,
    ),
    (
        "Spotifast Purple.json",
        r##"{
  "base": "dark",
  "colors": {
    "window": "#0f0b1a",
    "panel": "#151023",
    "surface": "#1e1730",
    "surface_hover": "#281f40",
    "surface_active": "#332852",
    "outline": "#2e2448",
    "text": "#f0ecfa",
    "secondary": "#b3a9cc",
    "dim": "#8a80a6",
    "accent": "#8b5cf6",
    "accent_hover": "#9d75f8",
    "on_accent": "#ffffff",
    "danger": "#f2557a",
    "warning": "#f5b84a"
  }
}
"##,
    ),
    (
        "Midnight.json",
        r##"{
  "base": "dark",
  "colors": {
    "window": "#0b1220",
    "panel": "#0f172a",
    "surface": "#172036",
    "surface_hover": "#1e2a45",
    "surface_active": "#26355a",
    "outline": "#1f2b47",
    "text": "#e2e8f0",
    "secondary": "#a0aec0",
    "dim": "#74809a",
    "accent": "#38bdf8",
    "accent_hover": "#5ccaf9",
    "on_accent": "#06121f",
    "danger": "#f87171",
    "warning": "#fbbf24"
  }
}
"##,
    ),
];

/// Installs the palettes into `directory`, creating it when missing: each one
/// not yet recorded in [`INSTALLED`] is written, unless something already has
/// its name, and recorded.
///
/// # Errors
///
/// When the folder, a palette or the record cannot be written.
pub fn install(directory: &Path) -> io::Result<()> {
    std::fs::create_dir_all(directory)?;
    let record = directory.join(INSTALLED);
    let mut installed: BTreeSet<String> = std::fs::read_to_string(&record)
        .map(|text| text.lines().map(str::to_owned).collect())
        .unwrap_or_default();
    let before = installed.len();
    for (name, contents) in FILES {
        if installed.contains(*name) {
            continue;
        }
        let path = directory.join(name);
        // Anything already there, even a broken link, is the user's.
        if std::fs::symlink_metadata(&path).is_err() {
            write_new(directory, name, contents)?;
        }
        installed.insert((*name).to_owned());
    }
    if installed.len() != before {
        let list: String = installed.iter().map(|name| format!("{name}\n")).collect();
        write_new(directory, INSTALLED, &list)?;
    }
    Ok(())
}

/// Writes `contents` to `name` in `directory` through a temporary file.
fn write_new(directory: &Path, name: &str, contents: &str) -> io::Result<()> {
    let temporary = directory.join(format!(".{name}.tmp"));
    let written = std::fs::write(&temporary, contents)
        .and_then(|()| std::fs::rename(&temporary, directory.join(name)));
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_palette_is_valid_json_with_a_base_and_colours() {
        for (name, text) in FILES {
            let json: serde_json::Value = serde_json::from_str(text).expect(name);
            assert!(
                matches!(json["base"].as_str(), Some("dark" | "light")),
                "{name}"
            );
            assert!(json["colors"]["accent"].is_string(), "{name}");
        }
    }

    #[test]
    fn installing_writes_each_once_and_leaves_a_deleted_one_deleted() {
        let directory =
            std::env::temp_dir().join(format!("spotifast-plus-themes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        install(&directory).unwrap();
        for (name, _) in FILES {
            assert!(directory.join(name).is_file(), "{name}");
        }
        std::fs::remove_file(directory.join(FILES[0].0)).unwrap();
        install(&directory).unwrap();
        assert!(!directory.join(FILES[0].0).exists());
        let _ = std::fs::remove_dir_all(&directory);
    }
}
