//! Local training packs under `training_pack/` and the commands that build or
//! merge them.
//!
//! A pack is either an exported folder (`v<version>/`) or its zip
//! (`training_pack_<version>.zip`); both are listed newest version first.

use std::path::{Path, PathBuf};

use crate::python::Launcher;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackKind {
    Dir,
    Zip,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrainingPack {
    pub path: PathBuf,
    pub version: String,
    pub kind: PackKind,
}

impl TrainingPack {
    pub fn label(&self) -> String {
        match self.kind {
            PackKind::Dir => format!("v{} (folder)", self.version),
            PackKind::Zip => format!("training_pack_{}.zip", self.version),
        }
    }
}

/// Split a directory entry name into a pack version and kind.
pub fn parse_pack_name(name: &str, is_dir: bool) -> Option<(String, PackKind)> {
    let version = if is_dir {
        name.strip_prefix('v')?
    } else {
        name.strip_prefix("training_pack_")?.strip_suffix(".zip")?
    };
    if version.is_empty() {
        return None;
    }
    Some((
        version.to_string(),
        if is_dir { PackKind::Dir } else { PackKind::Zip },
    ))
}

/// Local packs in `base`, newest version first (a folder before its zip).
pub fn list_packs(base: &Path) -> Vec<TrainingPack> {
    let Ok(read) = std::fs::read_dir(base) else {
        return Vec::new();
    };
    let mut packs: Vec<TrainingPack> = read
        .flatten()
        .filter_map(|item| {
            let path = item.path();
            let name = path.file_name()?.to_str()?;
            let is_dir = item.metadata().ok()?.is_dir();
            if !is_dir && path.extension().and_then(|ext| ext.to_str()) != Some("zip") {
                return None;
            }
            let (version, kind) = parse_pack_name(name, is_dir)?;
            Some(TrainingPack {
                path,
                version,
                kind,
            })
        })
        .collect();
    packs.sort_by(|a, b| {
        b.version
            .cmp(&a.version)
            .then_with(|| (a.kind == PackKind::Zip).cmp(&(b.kind == PackKind::Zip)))
            .then_with(|| a.path.cmp(&b.path))
    });
    packs
}

/// `export_training_pack.py --out <out> --version <version>`.
pub fn export_command(
    launcher: &Launcher,
    script: &Path,
    out: &Path,
    version: &str,
) -> Vec<String> {
    let out = out.display().to_string();
    launcher.script_command(script, &["--out", &out, "--version", version])
}

/// `import_training_pack.py --pack <pack>`.
pub fn import_command(launcher: &Launcher, script: &Path, pack: &Path) -> Vec<String> {
    let pack = pack.display().to_string();
    launcher.script_command(script, &["--pack", &pack])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::python::{Launcher, Platform};

    #[test]
    fn parse_pack_names() {
        assert_eq!(
            parse_pack_name("v2026-12-17", true),
            Some(("2026-12-17".to_string(), PackKind::Dir))
        );
        assert_eq!(
            parse_pack_name("training_pack_2026-12-17.zip", false),
            Some(("2026-12-17".to_string(), PackKind::Zip))
        );
        assert_eq!(parse_pack_name("v", true), None);
        assert_eq!(parse_pack_name("training_pack_.zip", false), None);
        assert_eq!(parse_pack_name("v2026-12-17", false), None);
        assert_eq!(parse_pack_name("training_pack_2026-12-17.zip", true), None);
        assert_eq!(parse_pack_name("notes.txt", false), None);
    }

    #[test]
    fn lists_and_sorts_packs() {
        let base = std::env::temp_dir().join(format!("training-list-{}", std::process::id()));
        std::fs::create_dir_all(base.join("v2026-12-02")).unwrap();
        std::fs::create_dir_all(base.join("v2026-12-17")).unwrap();
        std::fs::create_dir_all(base.join("scratch")).unwrap();
        std::fs::write(base.join("training_pack_2026-12-06.zip"), "zip").unwrap();
        std::fs::write(base.join("training_pack_2026-12-17.zip"), "zip").unwrap();
        std::fs::write(base.join("notes.txt"), "x").unwrap();
        let labels: Vec<String> = list_packs(&base).iter().map(TrainingPack::label).collect();
        assert_eq!(
            labels,
            vec![
                "v2026-12-17 (folder)",
                "training_pack_2026-12-17.zip",
                "training_pack_2026-12-06.zip",
                "v2026-12-02 (folder)",
            ]
        );
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn missing_dir_is_empty() {
        assert!(list_packs(Path::new("no-such-training-pack-dir")).is_empty());
    }

    #[test]
    fn export_and_import_command_shapes() {
        let launcher = Launcher::default_for(Platform::Windows);
        let export = export_command(
            &launcher,
            Path::new("scripts/export_training_pack.py"),
            Path::new("training_pack/v2026-12-22"),
            "2026-12-22",
        );
        assert_eq!(
            export,
            vec![
                "py",
                "-3.12",
                "scripts/export_training_pack.py",
                "--out",
                "training_pack/v2026-12-22",
                "--version",
                "2026-12-22",
            ]
        );
        let import = import_command(
            &launcher,
            Path::new("scripts/import_training_pack.py"),
            Path::new("training_pack_2026-12-22.zip"),
        );
        assert_eq!(
            import,
            vec![
                "py",
                "-3.12",
                "scripts/import_training_pack.py",
                "--pack",
                "training_pack_2026-12-22.zip",
            ]
        );
    }
}
