//! Release primitives: prepare, validate, manifest, stage. Never creates a
//! tag and never publishes a release. Port of the former `scripts/release.py`.

use regex::Regex;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[cfg(test)]
mod tests;

pub const REPO: &str = "zevem/neptune";
/// Insertion order is the asset order of the update manifest.
const PLATFORMS: &[(&str, &str)] = &[
	("macos-arm64", "dmg"),
	("macos-x64", "dmg"),
	("windows-x64", "exe"),
	("linux-x64-appimage", "AppImage"),
	("linux-x64-deb", "deb"),
];
const SEMVER: &str = r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?";

/// Runs the external tools the primitives drive; tests replace this to script
/// `gh` and openssl without a network.
pub trait Runner {
	fn run(&self, command: &[String]) -> std::io::Result<std::process::Output>;
}

/// The real runner: arguments in, captured output out.
pub struct System;

impl Runner for System {
	fn run(&self, command: &[String]) -> std::io::Result<std::process::Output> {
		std::process::Command::new(&command[0])
			.args(&command[1..])
			.output()
	}
}

fn ran(runner: &dyn Runner, command: &[&str]) -> Result<std::process::Output, String> {
	let owned: Vec<String> = command.iter().map(|part| part.to_string()).collect();
	runner
		.run(&owned)
		.map_err(|error| format!("{} failed: {error}", command[0]))
}

fn successful(runner: &dyn Runner, command: &[&str]) -> Result<(), String> {
	let output = ran(runner, command)?;
	if output.status.success() {
		return Ok(());
	}
	Err(format!(
		"{} failed: {}",
		command.join(" "),
		String::from_utf8_lossy(&output.stderr).trim()
	))
}

fn text(runner: &dyn Runner, command: &[&str]) -> Result<String, String> {
	let output = ran(runner, command)?;
	if !output.status.success() {
		return Err(format!("{} failed", command.join(" ")));
	}
	Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
fn named(process: &[String], step: &str) -> bool {
	process.len() > 2 && process[1] == "release" && process[2] == step
}

/// The split pieces of a strict SemVer version.
pub struct SemverParts {
	pub numbers: [String; 3],
	pub prerelease: Option<String>,
	pub build: Option<String>,
}

/// Strict SemVer without a `v` prefix, without leading zeros in a numeric
/// prerelease part, and representable by four unsigned 16-bit numbers.
pub fn semver_parts(version: &str) -> Result<SemverParts, String> {
	let pattern = Regex::new(SEMVER).expect("semver pattern");
	let captures = pattern
		.captures(version)
		.filter(|captures| &captures[0] == version)
		.ok_or_else(|| "Version must be strict SemVer (without a v prefix)".to_string())?;
	let prerelease = captures
		.get(4)
		.map(|part| part.as_str())
		.unwrap_or_default();
	if prerelease
		.split('.')
		.any(|part| part.len() > 1 && part.parse::<u64>().is_ok() && part.starts_with('0'))
	{
		return Err("Version must be strict SemVer (without a v prefix)".to_string());
	}
	for index in [1usize, 2, 3] {
		if captures[index]
			.parse::<u64>()
			.map(|part| part > 65535)
			.unwrap_or(true)
		{
			return Err("Version cannot be represented by Windows VERSIONINFO".to_string());
		}
	}
	Ok(SemverParts {
		numbers: [
			captures[1].to_string(),
			captures[2].to_string(),
			captures[3].to_string(),
		],
		prerelease: captures.get(4).map(|part| part.as_str().to_string()),
		build: captures.get(5).map(|part| part.as_str().to_string()),
	})
}

/// Returns whether the version is a prerelease.
pub fn version_info(version: &str) -> Result<bool, String> {
	semver_parts(version).map(|parts| parts.prerelease.is_some())
}

pub fn artifact_names(version: &str) -> Result<Vec<(String, String)>, String> {
	version_info(version)?;
	Ok(PLATFORMS
		.iter()
		.map(|(platform, extension)| {
			let name = format!(
				"Neptune-{version}-{}.{}",
				platform
					.trim_end_matches("-appimage")
					.trim_end_matches("-deb"),
				extension
			);
			(platform.to_string(), name)
		})
		.collect())
}

/// ISO calendar date, not just the shape: `2026-02-30` is rejected.
fn iso_date(date: &str) -> bool {
	let (year, rest) = match date.split_once('-') {
		Some(parts) => parts,
		None => return false,
	};
	let (month, day) = match rest.split_once('-') {
		Some(parts) => parts,
		None => return false,
	};
	let Ok(year) = year.parse::<i32>() else {
		return false;
	};
	let Ok(month) = month.parse::<u32>() else {
		return false;
	};
	let Ok(day) = day.parse::<u32>() else {
		return false;
	};
	let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
	let days = [
		31,
		if leap { 29 } else { 28 },
		31,
		30,
		31,
		30,
		31,
		31,
		30,
		31,
		30,
		31,
	];
	(1..=12).contains(&month) && (1..=days[month as usize - 1]).contains(&day)
}

fn changelog_sections(text: &str) -> Vec<(String, Option<String>, String)> {
	let header =
		Regex::new(r"^## \[([^\]]+)\](?: - (\d{4}-\d{2}-\d{2}))?[ \t]*$").expect("header pattern");
	let mut sections = Vec::new();
	let mut current: Option<(String, Option<String>, String)> = None;
	for line in text.lines() {
		if let Some(captures) = header.captures(line) {
			if let Some(section) = current.take() {
				sections.push(section);
			}
			current = Some((
				captures[1].to_string(),
				captures.get(2).map(|date| date.as_str().to_string()),
				String::new(),
			));
		} else if let Some(section) = current.as_mut() {
			section.2.push_str(line);
			section.2.push('\n');
		}
	}
	if let Some(section) = current.take() {
		sections.push(section);
	}
	sections
}

/// The release notes body from the single dated changelog section.
pub fn notes(root: &Path, version: &str) -> Result<String, String> {
	version_info(version)?;
	let text = fs::read_to_string(root.join("CHANGELOG.md")).map_err(|_| {
		"CHANGELOG.md must contain exactly one dated section for this version".to_string()
	})?;
	let matches: Vec<_> = changelog_sections(&text)
		.into_iter()
		.filter(|(name, _, _)| name == version)
		.collect();
	if matches.len() != 1 {
		return Err(
			"CHANGELOG.md must contain exactly one dated section for this version".to_string(),
		);
	}
	let (Some(date), body) = (&matches[0].1, matches[0].2.trim()) else {
		return Err(
			"CHANGELOG.md must contain exactly one dated section for this version".to_string(),
		);
	};
	if !iso_date(date) {
		return Err(
			"CHANGELOG.md must contain exactly one dated section for this version".to_string(),
		);
	}
	let bullet = Regex::new(r"(?m)^- \S").expect("bullet pattern");
	let placeholder = Regex::new(r"\b(TODO|TBD)\b").expect("placeholder pattern");
	if !body.contains("### What's New") || bullet.find(body).is_none() {
		return Err("Release requires meaningful What's New bullets".to_string());
	}
	if placeholder.find(body).is_some() {
		return Err("Release notes contain unfinished placeholders".to_string());
	}
	if body.len() > 32000 {
		return Err("Release notes exceed updater metadata budget".to_string());
	}
	Ok(format!("{body}\n"))
}

fn desktop_version(manifest_text: &str) -> Result<String, String> {
	let manifest: toml::Table = toml::from_str(manifest_text)
		.map_err(|error| format!("manifest does not parse: {error}"))?;
	manifest
		.get("package")
		.and_then(|package| package.get("version"))
		.and_then(|version| version.as_str())
		.map(String::from)
		.ok_or_else(|| "Tag must match neptune-terminal's Cargo.toml version".to_string())
}

/// The tag, the manifests and the updater key agree; the notes are complete.
/// Returns the version and whether it is a prerelease.
pub fn validate(root: &Path, tag: &str) -> Result<(String, bool), String> {
	let Some(version) = tag.strip_prefix('v') else {
		return Err("Release tag must start with v".to_string());
	};
	let prerelease = version_info(version)?;
	let manifest = fs::read_to_string(root.join("Cargo.toml"))
		.map_err(|_| "Tag must match neptune-terminal's Cargo.toml version".to_string())?;
	if desktop_version(&manifest)? != version {
		return Err("Tag must match neptune-terminal's Cargo.toml version".to_string());
	}
	let lock = fs::read_to_string(root.join("Cargo.lock"))
		.map_err(|_| "Cargo.lock desktop version disagrees with tag".to_string())?;
	let lock: toml::Table = toml::from_str(&lock)
		.map_err(|_| "Cargo.lock desktop version disagrees with tag".to_string())?;
	let mismatch = || "Cargo.lock desktop version disagrees with tag".to_string();
	let packages = lock
		.get("package")
		.and_then(|package| package.as_array())
		.ok_or_else(mismatch)?;
	let locked = packages
		.iter()
		.filter_map(|package| package.as_table())
		.find(|package| {
			package.get("name").and_then(|name| name.as_str()) == Some("neptune-terminal")
		})
		.and_then(|package| package.get("version"))
		.and_then(|version| version.as_str())
		.ok_or_else(mismatch)?;
	if locked != version {
		return Err(mismatch());
	}
	let public_key = fs::read_to_string(root.join("packaging/update-public-key.hex"))
		.map_err(|_| "Provision a valid Ed25519 update public key before release".to_string())?
		.trim()
		.to_string();
	let key = Regex::new(r"[0-9a-f]{64}").expect("key pattern");
	if key
		.find(&public_key)
		.map(|found| found.as_str() == public_key)
		!= Some(true)
	{
		return Err("Provision a valid Ed25519 update public key before release".to_string());
	}
	notes(root, version)?;
	Ok((version.to_string(), prerelease))
}

/// Splits `## [Unreleased]` and stamps the version into the manifests. No tag.
pub fn prepare(root: &Path, version: &str) -> Result<(), String> {
	version_info(version)?;
	let changelog_path = root.join("CHANGELOG.md");
	let changelog = fs::read_to_string(&changelog_path).map_err(|error| error.to_string())?;
	if changelog.contains(&format!("## [{version}]")) {
		return Err("Changelog already contains this version".to_string());
	}
	if changelog.matches("## [Unreleased]").count() != 1 {
		return Err("Expected exactly one Unreleased section".to_string());
	}
	let replacement = format!(
		"## [Unreleased]\n\n### What's New\n\n## [{version}] - {}",
		today_iso()
	);
	let new_changelog = changelog.replacen("## [Unreleased]", &replacement, 1);
	let manifest_path = root.join("Cargo.toml");
	let manifest = fs::read_to_string(&manifest_path).map_err(|error| error.to_string())?;
	let old_version = desktop_version(&manifest)?;
	let new_manifest = manifest.replacen(
		&format!("version = \"{old_version}\""),
		&format!("version = \"{version}\""),
		1,
	);
	let lock_path = root.join("Cargo.lock");
	let lock = fs::read_to_string(&lock_path).map_err(|error| error.to_string())?;
	let old_lock = format!("name = \"neptune-terminal\"\nversion = \"{old_version}\"");
	if !lock.contains(&old_lock) {
		return Err("Unexpected Cargo.lock desktop package".to_string());
	}
	let new_lock = lock.replacen(
		&old_lock,
		&format!("name = \"neptune-terminal\"\nversion = \"{version}\""),
		1,
	);
	// Validate notes before writing any prepared files.
	let preview = tempfile::tempdir().map_err(|error| error.to_string())?;
	fs::write(preview.path().join("CHANGELOG.md"), &new_changelog)
		.map_err(|error| error.to_string())?;
	notes(preview.path(), version)?;
	fs::write(&manifest_path, new_manifest).map_err(|error| error.to_string())?;
	fs::write(&lock_path, new_lock).map_err(|error| error.to_string())?;
	fs::write(&changelog_path, new_changelog).map_err(|error| error.to_string())?;
	println!(
		"Prepared {version}. Review the diff, commit through a PR, and wait for main CI. No tag created."
	);
	Ok(())
}

/// Today as `YYYY-MM-DD` in UTC, without pulling a date library.
fn today_iso() -> String {
	let seconds = std::time::SystemTime::now()
		.duration_since(std::time::UNIX_EPOCH)
		.expect("the clock is after the epoch")
		.as_secs() as i64;
	// Civil-from-days (Howard Hinnant's algorithm).
	let shifted = seconds / 86_400 + 719_468;
	let era = shifted.div_euclid(146_097);
	let in_era = shifted.rem_euclid(146_097);
	let year_of_era = (in_era - in_era / 1460 + in_era / 36_524 - in_era / 146_096) / 365;
	let year = year_of_era + era * 400;
	let day_of_year = in_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
	let month_shift = (5 * day_of_year + 2) / 153;
	let day = day_of_year - (153 * month_shift + 2) / 5 + 1;
	let month = if month_shift < 10 {
		month_shift + 3
	} else {
		month_shift - 9
	};
	let year = if month <= 2 { year + 1 } else { year };
	format!("{year:04}-{month:02}-{day:02}")
}

pub(crate) fn sha256(path: &Path) -> Result<String, String> {
	use sha2::Digest;
	let mut digest = sha2::Sha256::new();
	let mut source = fs::File::open(path).map_err(|error| error.to_string())?;
	std::io::copy(&mut source, &mut digest).map_err(|error| error.to_string())?;
	Ok(format!("{:x}", digest.finalize()))
}

fn openssl(runner: &dyn Runner, arguments: &[&str]) -> Result<Vec<u8>, String> {
	let output = ran(runner, arguments)?;
	if !output.status.success() {
		return Err(format!("{} failed", arguments.join(" ")));
	}
	Ok(output.stdout)
}

fn hex_decode(text: &str) -> Result<Vec<u8>, String> {
	(0..text.len() / 2)
		.map(|index| {
			u8::from_str_radix(&text[index * 2..index * 2 + 2], 16)
				.map_err(|error| error.to_string())
		})
		.collect()
}

fn hex_encode(bytes: &[u8]) -> String {
	bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
fn command(parts: &[&str]) -> Vec<String> {
	parts.iter().map(|part| part.to_string()).collect()
}

/// Signs the update metadata and writes the checksums of the final bytes.
pub fn manifest(
	root: &Path, version: &str, directory: &Path, commit: &str, runner: &dyn Runner,
) -> Result<(), String> {
	version_info(version)?;
	let expected = artifact_names(version)?;
	let present: Vec<String> = fs::read_dir(directory)
		.map_err(|error| error.to_string())?
		.filter_map(|entry| entry.ok())
		.map(|entry| entry.file_name().to_string_lossy().into_owned())
		.collect();
	if present.len() != expected.len() || expected.iter().any(|(_, name)| !present.contains(name)) {
		return Err("Refuse incomplete or unexpected release artifact set".to_string());
	}
	let sha = Regex::new(r"[0-9a-f]{40}").expect("commit pattern");
	if sha.find(commit).map(|found| found.as_str() == commit) != Some(true) {
		return Err("Expected full source commit SHA".to_string());
	}
	let mut assets = Vec::new();
	for (platform, name) in &expected {
		let path = directory.join(name);
		let size = path.metadata().map_err(|error| error.to_string())?.len();
		if !path.is_file() || size == 0 || size > 1024 * 1024 * 1024 {
			return Err(format!("Invalid artifact size: {name}"));
		}
		assets.push(json!({
			"platform": platform,
			"name": name,
			"size": size,
			"sha256": sha256(&path)?,
		}));
	}
	let payload = json!({
		"schema": 1,
		"repository": REPO,
		"version": version,
		"tag": format!("v{version}"),
		"commit": commit,
		"notes": notes(root, version)?,
		"assets": assets,
	});
	let manifest_path = directory.join("update-manifest.json");
	fs::write(&manifest_path, format!("{payload}\n")).map_err(|error| error.to_string())?;
	// Secret comes from the protected GitHub environment, never command arguments/logs.
	let private = std::env::var("UPDATE_SIGNING_KEY").unwrap_or_default();
	if private.is_empty() {
		return Err("Missing UPDATE_SIGNING_KEY; no unsigned update metadata allowed".to_string());
	}
	let temporary = tempfile::tempdir().map_err(|error| error.to_string())?;
	let key = temporary.path().join("key.pem");
	fs::write(&key, &private).map_err(|error| error.to_string())?;
	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;
		fs::set_permissions(&key, fs::Permissions::from_mode(0o600))
			.map_err(|error| error.to_string())?;
	}
	let key_string = key.to_string_lossy().into_owned();
	let public = openssl(
		runner,
		&[
			"openssl",
			"pkey",
			"-in",
			&key_string,
			"-pubout",
			"-outform",
			"DER",
		],
	)?;
	let prefix = [
		0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
	];
	let expected_key = hex_decode(
		&fs::read_to_string(root.join("packaging/update-public-key.hex"))
			.map_err(|error| error.to_string())?
			.trim(),
	)?;
	if public
		!= prefix
			.iter()
			.chain(expected_key.iter())
			.copied()
			.collect::<Vec<u8>>()
	{
		return Err("Signing key does not match embedded updater public key".to_string());
	}
	let signature = temporary.path().join("signature");
	let signature_string = signature.to_string_lossy().into_owned();
	successful(
		runner,
		&[
			"openssl",
			"pkeyutl",
			"-sign",
			"-rawin",
			"-inkey",
			&key_string,
			"-in",
			&manifest_path.to_string_lossy(),
			"-out",
			&signature_string,
		],
	)?;
	let stored = hex_encode(&fs::read(&signature).map_err(|error| error.to_string())?);
	fs::write(directory.join("update-manifest.sig"), format!("{stored}\n"))
		.map_err(|error| error.to_string())?;
	let mut entries: Vec<PathBuf> = fs::read_dir(directory)
		.map_err(|error| error.to_string())?
		.filter_map(|entry| entry.ok())
		.map(|entry| entry.path())
		.collect();
	entries.sort();
	let mut sums = String::new();
	for entry in entries {
		sums.push_str(&format!(
			"{}  {}\n",
			sha256(&entry)?,
			entry
				.file_name()
				.expect("a directory entry has a name")
				.to_string_lossy()
		));
	}
	fs::write(directory.join("SHA256SUMS"), sums).map_err(|error| error.to_string())?;
	Ok(())
}

/// Find drafts as well as published releases; the by-tag API excludes drafts.
pub fn release_for_tag(
	runner: &dyn Runner, tag: &str,
) -> Result<Option<serde_json::Value>, String> {
	let mut page = 1;
	let mut found = None;
	loop {
		let listing = text(
			runner,
			&[
				"gh",
				"api",
				&format!("repos/{REPO}/releases?per_page=100&page={page}"),
			],
		)
		.map_err(|_| "Cannot safely determine existing release state".to_string())?;
		let releases: serde_json::Value =
			serde_json::from_str(&listing).map_err(|_| "Invalid release listing".to_string())?;
		let Some(releases) = releases.as_array() else {
			return Err("Invalid release listing".to_string());
		};
		for release in releases {
			if release.get("tag_name").and_then(|name| name.as_str()) == Some(tag) {
				if found.is_some() {
					return Err("Ambiguous releases for the same tag".to_string());
				}
				found = Some(release.clone());
			}
		}
		if releases.len() < 100 {
			return Ok(found);
		}
		page += 1;
	}
}

/// Refresh a private draft with the artifacts; a published release is never
/// touched, including on workflow reruns.
pub fn stage(root: &Path, tag: &str, directory: &Path, runner: &dyn Runner) -> Result<(), String> {
	let (version, prerelease) = validate(root, tag)?;
	let prerelease = format!("--prerelease={prerelease}");
	let incomplete_title = format!("INCOMPLETE Neptune {version}");
	let incomplete_notes = "Incomplete draft. Wait for the Desktop release workflow to succeed before review/publication.";
	if let Some(existing) = release_for_tag(runner, tag)? {
		if existing.get("draft").and_then(serde_json::Value::as_bool) != Some(true) {
			return Err("Refuse to change an already published release".to_string());
		}
		successful(
			runner,
			&[
				"gh",
				"release",
				"edit",
				tag,
				"--repo",
				REPO,
				"--draft",
				&prerelease,
				"--title",
				&incomplete_title,
				"--notes",
				incomplete_notes,
			],
		)?;
		// A failed upload remains private. Remove stale artifacts before replacing.
		if let Some(assets) = existing.get("assets").and_then(serde_json::Value::as_array) {
			for asset in assets {
				let id = asset
					.get("id")
					.and_then(serde_json::Value::as_u64)
					.unwrap_or_default();
				successful(
					runner,
					&[
						"gh",
						"api",
						"--method",
						"DELETE",
						&format!("repos/{REPO}/releases/assets/{id}"),
					],
				)?;
			}
		}
	} else {
		successful(
			runner,
			&[
				"gh",
				"release",
				"create",
				tag,
				"--repo",
				REPO,
				"--verify-tag",
				"--draft",
				&prerelease,
				"--title",
				&incomplete_title,
				"--notes",
				incomplete_notes,
			],
		)?;
	}
	let mut uploads: Vec<&str> = vec!["gh", "release", "upload", tag, "--repo", REPO];
	let mut paths: Vec<PathBuf> = fs::read_dir(directory)
		.map_err(|error| error.to_string())?
		.filter_map(|entry| entry.ok())
		.map(|entry| entry.path())
		.collect();
	paths.sort();
	let names: Vec<String> = paths
		.iter()
		.map(|path| {
			path.file_name()
				.expect("a listed path")
				.to_string_lossy()
				.into_owned()
		})
		.collect();
	uploads.extend(names.iter().map(|name| name.as_str()));
	successful(runner, &uploads)?;
	let uploaded = release_for_tag(runner, tag)?;
	let uploaded = uploaded
		.filter(|release| release.get("draft").and_then(serde_json::Value::as_bool) == Some(true));
	let complete = uploaded
		.and_then(|release| {
			release
				.get("assets")
				.and_then(serde_json::Value::as_array)
				.map(|assets| {
					let remote: Vec<&str> = assets
						.iter()
						.filter_map(|asset| asset.get("name").and_then(serde_json::Value::as_str))
						.collect();
					remote.len() == names.len()
						&& remote
							.iter()
							.all(|name| names.contains(&(*name).to_string()))
				})
		})
		.unwrap_or(false);
	if !complete {
		return Err("Draft upload verification failed; do not publish".to_string());
	}
	let notes = directory
		.parent()
		.expect("the dist directory has a parent")
		.join("release-notes.md");
	successful(
		runner,
		&[
			"gh",
			"release",
			"edit",
			tag,
			"--repo",
			REPO,
			"--draft",
			&prerelease,
			"--title",
			&format!("Neptune {version}"),
			"--notes-file",
			&notes.to_string_lossy(),
		],
	)?;
	println!(
		"Complete draft uploaded. Review artifacts, provenance and native acceptance before publishing."
	);
	Ok(())
}

/// `cargo run -p xtask -- release <prepare|validate|manifest|stage> …`
pub fn cli(args: &[String]) -> ExitCode {
	let failure = |message: &str| -> ExitCode {
		eprintln!("{message}");
		ExitCode::FAILURE
	};
	let root = Path::new(env!("CARGO_MANIFEST_DIR"))
		.parent()
		.expect("the crate lives in the repository root")
		.to_path_buf();
	let Some(command) = args.first().map(String::as_str) else {
		return failure("usage: release <prepare|validate|manifest|stage> …");
	};
	match command {
		"prepare" => match prepare(&root, args.get(1).map(String::as_str).unwrap_or_default()) {
			Ok(()) => ExitCode::SUCCESS,
			Err(error) => failure(&error),
		},
		"validate" => {
			let result = validate(&root, args.get(1).map(String::as_str).unwrap_or_default());
			let (version, prerelease) = match result {
				Ok(result) => result,
				Err(error) => return failure(&error),
			};
			let mut rest = args[2..].iter();
			while let Some(flag) = rest.next().map(String::as_str) {
				match (flag, rest.next().map(String::as_str)) {
					("--github-output", Some(path)) => {
						let written = fs::OpenOptions::new()
							.append(true)
							.create(true)
							.open(path)
							.and_then(|mut file| {
								use std::io::Write;
								write!(file, "version={version}\nprerelease={prerelease}\n")
							});
						if written.is_err() {
							return failure("cannot write the workflow output");
						}
					}
					("--notes", Some(path)) => {
						let written = notes(&root, &version).and_then(|text| {
							fs::write(path, text).map_err(|error| error.to_string())
						});
						if written.is_err() {
							return failure("cannot write the release notes");
						}
					}
					_ => {
						return failure(
							"usage: release validate <tag> [--github-output FILE] [--notes FILE]",
						);
					}
				}
			}
			println!(
				"{{\"version\": \"{version}\", \"prerelease\": \"{}\"}}",
				if prerelease { "true" } else { "false" }
			);
			ExitCode::SUCCESS
		}
		"manifest" => {
			let usage = "usage: release manifest <version> <directory> --commit <sha>";
			let (Some(version), Some(directory)) = (args.get(1), args.get(2)) else {
				return failure(usage);
			};
			let Some(commit) = args
				.iter()
				.skip(3)
				.position(|part| part == "--commit")
				.and_then(|index| args.get(index + 4))
			else {
				return failure(usage);
			};
			match manifest(&root, version, Path::new(directory), commit, &System) {
				Ok(()) => ExitCode::SUCCESS,
				Err(error) => failure(&error),
			}
		}
		"stage" => {
			let (Some(tag), Some(directory)) = (args.get(1), args.get(2)) else {
				return failure("usage: release stage <tag> <directory>");
			};
			match stage(&root, tag, Path::new(directory), &System) {
				Ok(()) => ExitCode::SUCCESS,
				Err(error) => failure(&error),
			}
		}
		_ => failure("usage: release <prepare|validate|manifest|stage> …"),
	}
}
