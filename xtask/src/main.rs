//! Ember's package tooling, run from anywhere in the repo:
//!
//!   cargo run --manifest-path xtask/Cargo.toml -- <command>
//!
//! `pack [--out DIR] [--complete] [--tag TAG] KEY=BINARY...` writes
//! `DIR/roxr-ember.roxr` and `DIR/SHA256SUMS` (DIR is `dist` by default).
//! Each KEY is a platform key rox looks a native build up under, such as
//! `linux-x86_64`, and BINARY the build for it. The package's manifest is
//! `renderer.json` with `entry.native` cut down to the keys given, so it
//! never names a build the package doesn't hold. `--complete` refuses to
//! pack unless every platform `renderer.json` lists is given, and `--tag`
//! that the tag isn't `v` and the crate's version.
//!
//! `verify FILE [--rox ROX]` checks a `.roxr` against itself: every build
//! its manifest names is inside and runs, and nothing under `bin/` is
//! unnamed. With `--rox` it then asks rox's own `--check` and holds the
//! report to what Ember's package has to be.
//!
//! `version [--tag TAG]` checks Cargo.toml and `renderer.json` agree, and
//! the tag with them. `platform` prints this machine's platform key.

mod zip;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use zip::Entry;

const MANIFEST: &str = "renderer.json";
/// rox's own name for the other kind's manifest, refused in a `.roxr`.
const PLUGIN_MANIFEST: &str = "plugin.json";
const SUMS: &str = "SHA256SUMS";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match run(&args) {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("xtask: {why}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<String, String> {
    let root = repo();

    match args.split_first() {
        Some((verb, rest)) if verb == "pack" => {
            let asked = Pack::parse(rest, &root)?;
            let out = pack(&root, &asked)?;
            let report = verify(&out, None)?;
            let sum = std::fs::read_to_string(asked.out.join(SUMS)).map_err(io(&asked.out))?;

            Ok(format!("{report}\n{}", sum.trim_end()))
        }

        Some((verb, rest)) if verb == "verify" => match rest {
            [file] => verify(Path::new(file), None),
            [file, flag, rox] if flag == "--rox" => verify(Path::new(file), Some(Path::new(rox))),
            _ => Err("usage: verify FILE [--rox ROX]".to_string()),
        },

        Some((verb, rest)) if verb == "version" => {
            let tag = match rest {
                [] => None,
                [flag, tag] if flag == "--tag" => Some(tag.as_str()),
                _ => return Err("usage: version [--tag TAG]".to_string()),
            };
            let template = template(&root)?;

            version(&root, &template, tag)
        }

        Some((verb, [])) if verb == "platform" => Ok(platform()),

        _ => Err(
            "usage: pack [--out DIR] [--complete] [--tag TAG] KEY=BINARY... | verify FILE [--rox ROX] | version [--tag TAG] | platform"
                .to_string(),
        ),
    }
}

/// The repo's root, which holds `renderer.json`, wherever this is run from.
fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits in the repo")
        .to_path_buf()
}

/// rox's key for this machine, `manifest::platform()` in rox.
fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

#[derive(Debug, Default)]
struct Pack {
    out: PathBuf,
    complete: bool,
    tag: Option<String>,
    builds: Vec<(String, PathBuf)>,
}

impl Pack {
    fn parse(args: &[String], root: &Path) -> Result<Pack, String> {
        let mut asked = Pack {
            out: root.join("dist"),
            ..Pack::default()
        };
        let mut args = args.iter();

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--out" => asked.out = args.next().ok_or("--out takes a folder")?.into(),
                "--complete" => asked.complete = true,
                "--tag" => asked.tag = Some(args.next().ok_or("--tag takes a tag")?.clone()),
                build => {
                    let (key, path) = build
                        .split_once('=')
                        .ok_or_else(|| format!("{build} isn't KEY=BINARY"))?;
                    asked.builds.push((key.to_string(), path.into()));
                }
            }
        }

        if asked.builds.is_empty() {
            return Err("pack takes at least one KEY=BINARY".to_string());
        }

        Ok(asked)
    }
}

fn template(root: &Path) -> Result<Value, String> {
    let path = root.join(MANIFEST);
    let text = std::fs::read_to_string(&path).map_err(io(&path))?;

    serde_json::from_str(&text).map_err(|e| format!("{MANIFEST}: {e}"))
}

/// Writes the package and its checksum file, and answers the package's path.
fn pack(root: &Path, asked: &Pack) -> Result<PathBuf, String> {
    let template = template(root)?;
    version(root, &template, asked.tag.as_deref())?;

    let id = template["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or("renderer.json has no id")?;
    let listed = template["entry"]["native"]
        .as_object()
        .ok_or("renderer.json has no entry.native table")?;

    // Every key given has to be one the manifest lists, once.
    let mut given = HashSet::new();
    for (key, _) in &asked.builds {
        if !listed.contains_key(key) {
            return Err(format!("renderer.json lists no build for {key}"));
        }
        if !given.insert(key.as_str()) {
            return Err(format!("{key} is given twice"));
        }
    }

    if asked.complete {
        let missing: Vec<&str> = listed
            .keys()
            .map(String::as_str)
            .filter(|key| !given.contains(key))
            .collect();
        if !missing.is_empty() {
            return Err(format!("no build given for {}", missing.join(", ")));
        }
    }

    // The table cut down to what's given, in the manifest's own order.
    let native: Map<String, Value> = listed
        .iter()
        .filter(|(key, _)| given.contains(key.as_str()))
        .map(|(key, path)| (key.clone(), path.clone()))
        .collect();
    let mut manifest = template.clone();
    manifest["entry"]["native"] = Value::Object(native.clone());

    let mut text = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    text.push('\n');

    let mut entries = vec![Entry {
        name: MANIFEST.to_string(),
        data: text.into_bytes(),
        mode: 0o644,
    }];

    for file in previews(&template)? {
        let path = root.join(&file);
        entries.push(Entry {
            data: std::fs::read(&path).map_err(io(&path))?,
            name: file,
            mode: 0o644,
        });
    }

    for (key, binary) in &asked.builds {
        let name = native[key]
            .as_str()
            .ok_or_else(|| format!("the build for {key} isn't a path"))?;
        entries.push(Entry {
            name: name.to_string(),
            data: std::fs::read(binary).map_err(io(binary))?,
            mode: 0o755,
        });
    }

    let bytes = zip::write(entries)?;
    let file = format!("{id}.roxr");
    let out = asked.out.join(&file);
    std::fs::create_dir_all(&asked.out).map_err(io(&asked.out))?;

    // Written whole or not at all, so a failed pack never leaves a package
    // beside a checksum that doesn't match it.
    write_whole(&out, &bytes)?;
    let sum = format!("{}  {file}\n", hex(&Sha256::digest(&bytes)));
    write_whole(&asked.out.join(SUMS), sum.as_bytes())?;

    Ok(out)
}

/// Cargo.toml's version, the manifest's, and the tag's when one is given.
fn version(root: &Path, template: &Value, tag: Option<&str>) -> Result<String, String> {
    let path = root.join("Cargo.toml");
    let cargo = std::fs::read_to_string(&path).map_err(io(&path))?;
    let crate_version = package_version(&cargo).ok_or("Cargo.toml has no package version")?;

    let manifest_version = template["version"].as_str().unwrap_or_default();
    if manifest_version != crate_version {
        return Err(format!(
            "renderer.json says {manifest_version:?} and Cargo.toml {crate_version:?}"
        ));
    }

    if let Some(tag) = tag
        && tag.strip_prefix('v') != Some(crate_version)
    {
        return Err(format!("the tag {tag} isn't v{crate_version}"));
    }

    Ok(crate_version.to_string())
}

/// The `version` line under `[package]`.
fn package_version(cargo: &str) -> Option<&str> {
    let mut in_package = false;

    for line in cargo.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = line == "[package]";
            continue;
        }

        let Some(value) = line.strip_prefix("version") else {
            continue;
        };
        if in_package && let Some(value) = value.trim_start().strip_prefix('=') {
            return Some(value.trim().trim_matches('"'));
        }
    }

    None
}

fn previews(manifest: &Value) -> Result<Vec<String>, String> {
    let Some(listed) = manifest["meta"]["previews"].as_array() else {
        return Ok(Vec::new());
    };

    listed
        .iter()
        .map(|preview| {
            preview["file"]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| "a preview has no file".to_string())
        })
        .collect()
}

/// A `.roxr` held to what Ember's package has to be. Answers a line naming
/// what it holds.
fn verify(file: &Path, rox: Option<&Path>) -> Result<String, String> {
    if file.extension().and_then(|ext| ext.to_str()) != Some("roxr") {
        return Err(format!("{} isn't a .roxr", file.display()));
    }

    let bytes = std::fs::read(file).map_err(io(file))?;
    let platforms = verify_bytes(&bytes).map_err(|why| format!("{}: {why}", file.display()))?;
    let mut said = format!(
        "{}: {} bytes, builds for {}",
        file.display(),
        bytes.len(),
        platforms.join(", ")
    );

    if let Some(rox) = rox {
        said.push_str(&format!("\n{}", ask_rox(rox, file)?));
    }

    Ok(said)
}

/// The platforms the package holds builds for, in the manifest's order.
fn verify_bytes(bytes: &[u8]) -> Result<Vec<String>, String> {
    let entries = zip::read(bytes)?;
    let mut folded = HashSet::new();
    for entry in &entries {
        zip::safe_name(&entry.name)?;
        if !folded.insert(entry.name.to_lowercase()) {
            return Err(format!("{} is in the package twice", entry.name));
        }
    }

    let find = |name: &str| entries.iter().find(|entry| entry.name == name);
    if find(PLUGIN_MANIFEST).is_some() {
        return Err(format!(
            "it holds {PLUGIN_MANIFEST}, which makes it a plugin's"
        ));
    }

    let manifest = find(MANIFEST).ok_or_else(|| format!("it holds no {MANIFEST}"))?;
    let manifest: Value =
        serde_json::from_slice(&manifest.data).map_err(|e| format!("{MANIFEST}: {e}"))?;
    if !manifest["capabilities"]["renderer"].is_object() {
        return Err(format!("{MANIFEST} doesn't declare capabilities.renderer"));
    }

    let native = manifest["entry"]["native"]
        .as_object()
        .filter(|native| !native.is_empty())
        .ok_or_else(|| format!("{MANIFEST} names no native build"))?;

    let mut named = HashSet::new();
    for (key, path) in native {
        let path = path
            .as_str()
            .ok_or_else(|| format!("the build for {key} isn't a path"))?;
        let build = find(path).ok_or_else(|| {
            format!("{MANIFEST} names {path} for {key}, and the package doesn't hold it")
        })?;

        // rox unpacks a file without its bit as 0644, and it won't start.
        if !key.starts_with("windows-") && build.mode & 0o100 == 0 {
            return Err(format!("{path} for {key} isn't executable"));
        }
        named.insert(path);
    }

    // A build nothing names is a manifest out of step with the package.
    if let Some(stray) = entries
        .iter()
        .find(|entry| entry.name.starts_with("bin/") && !named.contains(entry.name.as_str()))
    {
        return Err(format!(
            "{} is in the package and {MANIFEST} names it for no platform",
            stray.name
        ));
    }

    for preview in previews(&manifest)? {
        if find(&preview).is_none() {
            return Err(format!(
                "{MANIFEST} lists {preview}, and the package doesn't hold it"
            ));
        }
    }

    Ok(native.keys().cloned().collect())
}

/// rox's own `--check` on the package, held to a sandboxed renderer that
/// loads as a `.roxr`.
fn ask_rox(rox: &Path, file: &Path) -> Result<String, String> {
    let output = std::process::Command::new(rox)
        .arg("--check")
        .arg(file)
        .output()
        .map_err(|e| format!("{}: {e}", rox.display()))?;
    let report: Value = serde_json::from_slice(&output.stdout).map_err(|e| {
        format!(
            "rox --check printed no report ({e}): {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
    })?;

    let expect = |key: &str, want: Value| {
        if report[key] == want {
            Ok(())
        } else {
            Err(format!(
                "rox --check says {key} is {}, not {want}: {}",
                report[key],
                report["refused"].as_str().unwrap_or("")
            ))
        }
    };
    expect("ok", Value::Bool(true))?;
    expect("format", Value::from("roxr"))?;
    expect("kind", Value::from("renderer"))?;
    expect("sandboxed", Value::Bool(true))?;

    Ok(format!(
        "rox --check: ok, {} {} {}, sandbox {}",
        report["format"], report["kind"], report["id"], report["sandbox"]
    ))
}

fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);

    std::fs::write(&tmp, bytes).map_err(io(&tmp))?;
    std::fs::rename(&tmp, path).map_err(io(path))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn io(path: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Scratch {
            let dir =
                std::env::temp_dir().join(format!("ember-xtask-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();

            Scratch(dir)
        }

        fn write(&self, rel: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, bytes).unwrap();

            path
        }

        /// A repo with Ember's own manifest and two made-up builds.
        fn repo(&self) -> PathBuf {
            let root = self.0.join("repo");
            std::fs::create_dir_all(root.join("previews")).unwrap();

            let real = repo();
            std::fs::copy(real.join(MANIFEST), root.join(MANIFEST)).unwrap();
            std::fs::copy(real.join("Cargo.toml"), root.join("Cargo.toml")).unwrap();
            for preview in previews(&template(&real).unwrap()).unwrap() {
                std::fs::copy(real.join(&preview), root.join(&preview)).unwrap();
            }

            self.write("builds/linux", b"\x7fELF linux");
            self.write("builds/windows.exe", b"MZ windows");

            root
        }

        fn asked(&self, builds: &[(&str, &str)]) -> Pack {
            Pack {
                out: self.0.join("dist"),
                builds: builds
                    .iter()
                    .map(|(key, file)| (key.to_string(), self.0.join("builds").join(file)))
                    .collect(),
                ..Pack::default()
            }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_package_names_only_the_builds_it_holds() {
        let scratch = Scratch::new("names");
        let root = scratch.repo();

        let asked = scratch.asked(&[("linux-x86_64", "linux"), ("windows-x86_64", "windows.exe")]);
        let out = pack(&root, &asked).unwrap();

        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(
            verify_bytes(&bytes).unwrap(),
            ["linux-x86_64", "windows-x86_64"]
        );

        let entries = zip::read(&bytes).unwrap();
        let manifest: Value =
            serde_json::from_slice(&entries.iter().find(|e| e.name == MANIFEST).unwrap().data)
                .unwrap();
        let keys: Vec<&String> = manifest["entry"]["native"]
            .as_object()
            .unwrap()
            .keys()
            .collect();
        assert_eq!(keys, ["linux-x86_64", "windows-x86_64"]);

        let linux = entries
            .iter()
            .find(|e| e.name == "bin/linux-x86_64/roxr-ember")
            .unwrap();
        assert_eq!(
            (linux.mode, linux.data.as_slice()),
            (0o755, &b"\x7fELF linux"[..])
        );

        let sums = std::fs::read_to_string(asked.out.join(SUMS)).unwrap();
        assert_eq!(
            sums,
            format!("{}  roxr-ember.roxr\n", hex(&Sha256::digest(&bytes)))
        );
    }

    #[cfg(unix)]
    #[test]
    fn packing_twice_gives_the_same_bytes() {
        use std::os::unix::fs::PermissionsExt;

        let scratch = Scratch::new("stable");
        let root = scratch.repo();
        let asked = scratch.asked(&[("linux-x86_64", "linux")]);
        let first = std::fs::read(pack(&root, &asked).unwrap()).unwrap();

        // A fresh mtime and a build that lost its bit on the way change nothing.
        let build = scratch.write("builds/linux", b"\x7fELF linux");
        std::fs::set_permissions(&build, std::fs::Permissions::from_mode(0o600)).unwrap();
        let second = std::fs::read(pack(&root, &asked).unwrap()).unwrap();

        assert_eq!(first, second);
    }

    #[test]
    fn a_platform_the_manifest_doesnt_list_is_refused() {
        let scratch = Scratch::new("unlisted");
        let root = scratch.repo();

        let err = pack(&root, &scratch.asked(&[("linux-riscv64", "linux")])).unwrap_err();
        assert!(err.contains("linux-riscv64"), "{err}");
    }

    #[test]
    fn complete_refuses_a_missing_platform() {
        let scratch = Scratch::new("complete");
        let root = scratch.repo();

        let mut asked = scratch.asked(&[("linux-x86_64", "linux")]);
        asked.complete = true;
        let err = pack(&root, &asked).unwrap_err();
        assert!(err.contains("macos-aarch64"), "{err}");
        assert!(!asked.out.join("roxr-ember.roxr").exists());
    }

    #[test]
    fn a_tag_has_to_be_the_version() {
        let root = repo();
        let template = template(&root).unwrap();
        let ours = format!("v{}", template["version"].as_str().unwrap());

        assert!(version(&root, &template, Some(&ours)).is_ok());
        assert!(version(&root, &template, Some("v0.0.0-not")).is_err());
        assert!(version(&root, &template, Some(&ours[1..])).is_err());
    }

    #[test]
    fn the_package_version_is_read_from_its_own_table() {
        let cargo =
            "[package]\nname = \"a\"\nversion = \"1.2.3\"\n\n[dependencies]\nversion = \"9\"\n";
        assert_eq!(package_version(cargo), Some("1.2.3"));

        let late = "[dependencies]\nversion = \"9\"\n[package]\nversion = \"1.0.0\"\n";
        assert_eq!(package_version(late), Some("1.0.0"));
    }

    fn package(manifest: &Value, files: &[(&str, u32)]) -> Vec<u8> {
        let mut entries = vec![Entry {
            name: MANIFEST.to_string(),
            data: serde_json::to_vec(manifest).unwrap(),
            mode: 0o644,
        }];
        for (name, mode) in files {
            entries.push(Entry {
                name: name.to_string(),
                data: b"build".to_vec(),
                mode: *mode,
            });
        }

        zip::write(entries).unwrap()
    }

    fn manifest_naming(builds: &[(&str, &str)]) -> Value {
        let native: Map<String, Value> = builds
            .iter()
            .map(|(key, path)| (key.to_string(), Value::from(*path)))
            .collect();

        serde_json::json!({
            "id": "roxr-ember",
            "entry": { "native": native },
            "capabilities": { "renderer": { "label": "Ember" } },
        })
    }

    #[test]
    fn a_manifest_naming_a_build_that_isnt_inside_is_refused() {
        let manifest = manifest_naming(&[
            ("linux-x86_64", "bin/linux-x86_64/roxr-ember"),
            ("linux-aarch64", "bin/linux-aarch64/roxr-ember"),
        ]);
        let bytes = package(&manifest, &[("bin/linux-x86_64/roxr-ember", 0o755)]);

        let err = verify_bytes(&bytes).unwrap_err();
        assert!(err.contains("bin/linux-aarch64/roxr-ember"), "{err}");
    }

    #[test]
    fn a_build_the_manifest_doesnt_name_is_refused() {
        let manifest = manifest_naming(&[("linux-x86_64", "bin/linux-x86_64/roxr-ember")]);
        let bytes = package(
            &manifest,
            &[
                ("bin/linux-x86_64/roxr-ember", 0o755),
                ("bin/macos-aarch64/roxr-ember", 0o755),
            ],
        );

        let err = verify_bytes(&bytes).unwrap_err();
        assert!(err.contains("bin/macos-aarch64"), "{err}");
    }

    #[test]
    fn a_build_without_its_bit_is_refused() {
        let manifest = manifest_naming(&[("linux-x86_64", "bin/linux-x86_64/roxr-ember")]);
        let bytes = package(&manifest, &[("bin/linux-x86_64/roxr-ember", 0o644)]);

        assert!(
            verify_bytes(&bytes)
                .unwrap_err()
                .contains("isn't executable")
        );
    }

    #[test]
    fn a_plugin_manifest_is_refused() {
        let manifest = manifest_naming(&[("linux-x86_64", "bin/linux-x86_64/roxr-ember")]);
        let mut entries = zip::read(&package(
            &manifest,
            &[("bin/linux-x86_64/roxr-ember", 0o755)],
        ))
        .unwrap();
        entries.push(Entry {
            name: PLUGIN_MANIFEST.to_string(),
            data: b"{}".to_vec(),
            mode: 0o644,
        });

        let bytes = zip::write(entries).unwrap();
        assert!(verify_bytes(&bytes).unwrap_err().contains("plugin"));
    }
}
