//! Owner-authorized, notes-only repair of the existing public RC2/RC3/RC4
//! metadata. This is an exception to release asset immutability, not another
//! release build. It never creates a tag/release, changes publication flags or
//! uploads installers. Port of the former `scripts/correct_release_notes.py`.

use regex::Regex;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::release::{self, Runner, System};

const TAGS: &[&str] = &["v0.1.0-rc.2", "v0.1.0-rc.3", "v0.1.0-rc.4"];
const METADATA: &[&str] = &["SHA256SUMS", "update-manifest.json", "update-manifest.sig"];
const OLD_STATUS: &str = "- This candidate is a private draft for acceptance testing. Full native acceptance\n  on every platform remains pending; it is not a production-stable release.";
const NEW_STATUS: &str = "- Full native acceptance on every platform remains pending; this is a release\n  candidate, not a production-stable release.";
const OLD_CHANNEL: &str = "- Private drafts are excluded from website downloads and automatic updates.\n  Automatic updates never downgrade; install this candidate manually for testing.";
const NEW_CHANNEL: &str = "- This release candidate is available through the Beta channel. Automatic\n  updates never downgrade; select Beta in Preferences → Updates to receive previews.";

fn ensure(condition: bool, message: &str) -> Result<(), String> {
	if condition {
		Ok(())
	} else {
		Err(message.to_string())
	}
}

/// The only permitted repair: the two original private-draft notes.
pub fn corrected_notes(notes: &str) -> Result<String, String> {
	ensure(
		notes.matches(OLD_STATUS).count() == 1 && notes.matches(OLD_CHANNEL).count() == 1,
		"Expected exactly the two original private-draft notes; refuse any other repair",
	)?;
	Ok(notes
		.replace(OLD_STATUS, NEW_STATUS)
		.replace(OLD_CHANNEL, NEW_CHANNEL))
}

/// Everything but the notes must stay byte-identical.
pub fn only_notes_changed(before: &Value, after: &Value) -> Result<(), String> {
	let notes = before
		.get("notes")
		.and_then(Value::as_str)
		.unwrap_or_default();
	let corrected = corrected_notes(notes)?;
	let mut expected = before.clone();
	if let Some(object) = expected.as_object_mut() {
		object.insert("notes".to_string(), Value::String(corrected));
	}
	ensure(
		after.clone() == expected,
		"Only the two private-draft notes may change; installer/source identity must remain identical",
	)
}

fn gh_json(runner: &dyn Runner, path: &str) -> Result<Value, String> {
	let output = runner
		.run(&command(&["gh", "api", path]))
		.map_err(|error| error.to_string())?;
	if !output.status.success() {
		return Err(format!("{} failed", path));
	}
	serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())
}

fn snapshot(runner: &dyn Runner, tag: &str) -> Result<Value, String> {
	ensure(
		TAGS.contains(&tag),
		"This one-time repair is limited to public RC2, RC3 and RC4",
	)?;
	let Some(remote) = release::release_for_tag(runner, tag)? else {
		return Err("Expected an editable, published prerelease".to_string());
	};
	ensure(
		remote.get("draft").and_then(Value::as_bool) == Some(false)
			&& remote.get("prerelease").and_then(Value::as_bool) == Some(true)
			&& remote.get("immutable").and_then(Value::as_bool) == Some(false),
		"Expected an editable, published prerelease",
	)?;
	let expected = release::artifact_names(tag.strip_prefix('v').expect("tags carry v"))?
		.into_iter()
		.map(|(_, name)| name)
		.chain(METADATA.iter().map(|name| name.to_string()))
		.collect::<Vec<_>>();
	let assets = remote
		.get("assets")
		.and_then(Value::as_array)
		.cloned()
		.unwrap_or_default();
	let digest = Regex::new(r"sha256:[0-9a-f]{64}").expect("digest pattern");
	ensure(
		assets.len() == expected.len()
			&& assets
				.iter()
				.filter_map(|asset| asset.get("name").and_then(Value::as_str))
				.all(|name| expected.contains(&name.to_string())),
		"Expected exactly five installers and three integrity assets",
	)?;
	ensure(
		assets.iter().all(|asset| {
			asset
				.get("digest")
				.and_then(Value::as_str)
				.is_some_and(|value| {
					digest
						.find(value)
						.map(|found| found.as_str() == value)
						.unwrap_or(false)
				})
		}),
		"GitHub must provide SHA256 digests for every existing asset",
	)?;
	let picked = [
		"id",
		"tag_name",
		"draft",
		"prerelease",
		"immutable",
		"published_at",
		"name",
		"body",
	];
	let release_fields: Value = picked
		.iter()
		.map(|key| {
			(
				key.to_string(),
				remote.get(key).cloned().unwrap_or(Value::Null),
			)
		})
		.collect::<serde_json::Map<String, Value>>()
		.into();
	let asset_fields: Value = assets
		.iter()
		.map(|asset| {
			let name = asset
				.get("name")
				.and_then(Value::as_str)
				.expect("asset name");
			let fields: serde_json::Map<String, Value> = ["id", "size", "digest"]
				.iter()
				.map(|key| {
					(
						key.to_string(),
						asset.get(key).cloned().unwrap_or(Value::Null),
					)
				})
				.collect();
			(name.to_string(), Value::Object(fields))
		})
		.collect::<serde_json::Map<String, Value>>()
		.into();
	Ok(json!({
		"release": release_fields,
		"tag": gh_json(runner, &format!("repos/{}/git/ref/tags/{tag}", release::REPO))?.get("object").cloned().unwrap_or(Value::Null),
		"assets": asset_fields,
	}))
}

fn verify_signature(root: &Path, directory: &Path) -> Result<(), String> {
	let signature = fs::read_to_string(directory.join("update-manifest.sig"))
		.map_err(|error| error.to_string())?
		.trim()
		.to_string();
	let signature_shape = Regex::new(r"[0-9a-f]{128}").expect("signature pattern");
	ensure(
		signature_shape
			.find(&signature)
			.map(|found| found.as_str() == signature)
			.unwrap_or(false),
		"Invalid signature format",
	)?;
	let public = fs::read_to_string(root.join("packaging/update-public-key.hex"))
		.map_err(|error| error.to_string())?
		.trim()
		.to_string();
	let key_shape = Regex::new(r"[0-9a-f]{64}").expect("key pattern");
	ensure(
		key_shape
			.find(&public)
			.map(|found| found.as_str() == public)
			.unwrap_or(false),
		"Invalid committed updater trust key",
	)?;
	let temporary = tempfile::tempdir().map_err(|error| error.to_string())?;
	let key = temporary.path().join("public.der");
	let signature_path = temporary.path().join("signature");
	fs::write(
		&key,
		hex_bytes(&format!("302a300506032b6570032100{public}"))?,
	)
	.map_err(|error| error.to_string())?;
	fs::write(&signature_path, hex_bytes(&signature)?).map_err(|error| error.to_string())?;
	let output = System
		.run(&command(&[
			"openssl",
			"pkeyutl",
			"-verify",
			"-pubin",
			"-keyform",
			"DER",
			"-inkey",
			&key.to_string_lossy(),
			"-rawin",
			"-in",
			&directory.join("update-manifest.json").to_string_lossy(),
			"-sigfile",
			&signature_path.to_string_lossy(),
		]))
		.map_err(|error| error.to_string())?;
	ensure(
		output.status.success(),
		"The recorded signature does not verify",
	)
}

fn checksums(directory: &Path) -> Result<std::collections::BTreeMap<String, String>, String> {
	let record = Regex::new(r"[0-9a-f]{64}  [A-Za-z0-9.+~-]+").expect("checksum pattern");
	let mut result = std::collections::BTreeMap::new();
	for line in fs::read_to_string(directory.join("SHA256SUMS"))
		.map_err(|error| error.to_string())?
		.lines()
	{
		ensure(
			record
				.find(line)
				.map(|found| found.as_str() == line)
				.unwrap_or(false),
			"Invalid checksum record",
		)?;
		let (digest, name) = line
			.split_once("  ")
			.expect("the record pattern has two spaces");
		ensure(!result.contains_key(name), "Duplicate checksum record")?;
		result.insert(name.to_string(), digest.to_string());
	}
	Ok(result)
}

fn validate_preparation(root: &Path, directory: &Path) -> Result<(Value, Value), String> {
	let baseline: Value = serde_json::from_str(
		&fs::read_to_string(directory.join("baseline.json")).map_err(|error| error.to_string())?,
	)
	.map_err(|error| error.to_string())?;
	let before = directory.join("before");
	let after = directory.join("after");
	let tag = baseline
		.pointer("/release/tag_name")
		.and_then(Value::as_str)
		.ok_or_else(|| "Unexpected repair tag".to_string())?;
	ensure(TAGS.contains(&tag), "Unexpected repair tag")?;
	for name in METADATA {
		ensure(
			format!("sha256:{}", release::sha256(&before.join(name))?)
				== baseline
					.pointer(&format!("/assets/{name}/digest"))
					.and_then(Value::as_str)
					.unwrap_or_default(),
			"Original metadata differs from the recorded GitHub release",
		)?;
	}
	verify_signature(root, &before)?;
	let original: Value = serde_json::from_slice(
		&fs::read(before.join("update-manifest.json")).map_err(|error| error.to_string())?,
	)
	.map_err(|error| error.to_string())?;
	let updated: Value = serde_json::from_slice(
		&fs::read(after.join("update-manifest.json")).map_err(|error| error.to_string())?,
	)
	.map_err(|error| error.to_string())?;
	only_notes_changed(&original, &updated)?;
	let identity = Regex::new(r"[0-9a-f]{40}").expect("commit pattern");
	let commit = original
		.get("commit")
		.and_then(Value::as_str)
		.unwrap_or_default();
	ensure(
		original.get("tag").and_then(Value::as_str) == Some(tag)
			&& original.get("version").and_then(Value::as_str) == Some(&tag[1..])
			&& original.get("repository").and_then(Value::as_str) == Some(release::REPO)
			&& original.get("schema").and_then(Value::as_i64) == Some(1)
			&& identity
				.find(commit)
				.map(|found| found.as_str() == commit)
				.unwrap_or(false),
		"Invalid original manifest identity",
	)?;
	ensure(
		updated.get("notes").and_then(Value::as_str)
			== Some(release::notes(root, &tag[1..])?.as_str()),
		"Prepared correction must match the reviewed changelog exactly",
	)?;
	let expected = release::artifact_names(&tag[1..])?;
	ensure(
		original
			.get("assets")
			.and_then(Value::as_array)
			.is_some_and(|assets| {
				assets.len() == expected.len()
					&& assets
						.iter()
						.filter_map(|asset| asset.get("platform").and_then(Value::as_str))
						.all(|platform| expected.iter().any(|(known, _)| known == platform))
			}),
		"Incomplete original manifest",
	)?;
	let old_sums = checksums(&before)?;
	ensure(
		old_sums.len() == expected.len() + METADATA.len()
			&& expected.iter().all(|(_, name)| old_sums.contains_key(name))
			&& METADATA.iter().all(|name| old_sums.contains_key(*name)),
		"Incomplete original checksums",
	)?;
	let assets = original
		.get("assets")
		.and_then(Value::as_array)
		.cloned()
		.unwrap_or_default();
	for asset in &assets {
		let platform = asset
			.get("platform")
			.and_then(Value::as_str)
			.unwrap_or_default();
		let name = expected
			.iter()
			.find(|(known, _)| known == platform)
			.map(|(_, name)| name.as_str())
			.unwrap_or_default();
		let remote = baseline
			.pointer(&format!("/assets/{name}"))
			.cloned()
			.unwrap_or(Value::Null);
		ensure(
			asset.get("name").and_then(Value::as_str) == Some(name)
				&& asset.get("size").and_then(Value::as_u64)
					== remote.get("size").and_then(Value::as_u64)
				&& remote
					.get("size")
					.and_then(Value::as_u64)
					.unwrap_or_default()
					> 0 && format!(
				"sha256:{}",
				asset
					.get("sha256")
					.and_then(Value::as_str)
					.unwrap_or_default()
			) == remote
				.get("digest")
				.and_then(Value::as_str)
				.unwrap_or_default()
				&& old_sums.get(name).map(|sum| sum.as_str())
					== asset.get("sha256").and_then(Value::as_str),
			"Original installer identity disagrees with GitHub/checksums",
		)?;
	}
	for name in METADATA {
		ensure(
			old_sums.get(*name).map(String::as_str)
				== Some(release::sha256(&before.join(name))?.as_str()),
			"Original metadata checksum mismatch",
		)?;
	}
	Ok((baseline, original))
}

fn hex_bytes(text: &str) -> Result<Vec<u8>, String> {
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

fn command(parts: &[&str]) -> Vec<String> {
	parts.iter().map(|part| part.to_string()).collect()
}

fn prepare(root: &Path, runner: &dyn Runner, tag: &str, directory: &Path) -> Result<(), String> {
	ensure(!directory.exists(), "Use a fresh correction directory")?;
	fs::create_dir_all(directory).map_err(|error| error.to_string())?;
	let baseline = snapshot(runner, tag)?;
	fs::write(
		directory.join("baseline.json"),
		format!(
			"{}\n",
			serde_json::to_string_pretty(&baseline).map_err(|error| error.to_string())?
		),
	)
	.map_err(|error| error.to_string())?;
	for name in ["before", "after", "evidence"] {
		fs::create_dir(directory.join(name)).map_err(|error| error.to_string())?;
	}
	let downloaded = tempfile::tempdir().map_err(|error| error.to_string())?;
	successful(command(&[
		"gh",
		"release",
		"download",
		tag,
		"--repo",
		release::REPO,
		"--dir",
		&downloaded.path().to_string_lossy(),
	]))?;
	let listed: Vec<String> = fs::read_dir(downloaded.path())
		.map_err(|error| error.to_string())?
		.filter_map(|entry| entry.ok())
		.map(|entry| entry.file_name().to_string_lossy().into_owned())
		.collect();
	let keys: Vec<String> = baseline
		.get("assets")
		.and_then(Value::as_object)
		.map(|assets| assets.keys().cloned().collect::<Vec<String>>())
		.unwrap_or_default();
	ensure(
		listed.len() == keys.len() && keys.iter().all(|name| listed.contains(name)),
		"Downloaded asset set changed",
	)?;
	for name in &keys {
		let path = downloaded.path().join(name);
		let size = path.metadata().map_err(|error| error.to_string())?.len();
		ensure(
			size == baseline
				.pointer(&format!("/assets/{name}/size"))
				.and_then(Value::as_u64)
				.unwrap_or_default()
				&& format!("sha256:{}", release::sha256(&path)?)
					== baseline
						.pointer(&format!("/assets/{name}/digest"))
						.and_then(Value::as_str)
						.unwrap_or_default(),
			"Downloaded asset digest mismatch",
		)?;
	}
	for name in METADATA {
		fs::copy(
			downloaded.path().join(name),
			directory.join("before").join(name),
		)
		.map_err(|error| error.to_string())?;
	}
	let original: Value = serde_json::from_slice(
		&fs::read(directory.join("before/update-manifest.json"))
			.map_err(|error| error.to_string())?,
	)
	.map_err(|error| error.to_string())?;
	let commit = String::from_utf8(
		System
			.run(&command(&[
				"git",
				"rev-parse",
				&format!("{tag}^{{commit}}"),
			]))
			.map_err(|error| error.to_string())?
			.stdout,
	)
	.map_err(|error| error.to_string())?
	.trim()
	.to_string();
	ensure(
		original.get("commit").and_then(Value::as_str) == Some(commit.as_str()),
		"Original manifest source disagrees with the preserved tag",
	)?;
	successful(command(&[
		"git",
		"merge-base",
		"--is-ancestor",
		&commit,
		"HEAD",
	]))?;
	let corrected = corrected_notes(
		original
			.get("notes")
			.and_then(Value::as_str)
			.unwrap_or_default(),
	)?;
	let updated = {
		let mut updated = original.clone();
		if let Some(object) = updated.as_object_mut() {
			object.insert("notes".to_string(), Value::String(corrected));
		}
		updated
	};
	fs::write(
		directory.join("after/update-manifest.json"),
		format!(
			"{}\n",
			serde_json::to_string(&updated).map_err(|error| error.to_string())?
		),
	)
	.map_err(|error| error.to_string())?;
	validate_preparation(root, directory)?;
	for name in &keys {
		let output_path = directory
			.join("evidence")
			.join(format!("{name}.original-attestation.json"));
		successful(command(&[
			"gh",
			"attestation",
			"verify",
			&downloaded.path().join(name).to_string_lossy(),
			"--repo",
			release::REPO,
			"--signer-workflow",
			&format!("{}/.github/workflows/release.yml", release::REPO),
			"--source-digest",
			&commit,
			"--signer-digest",
			&commit,
			"--source-ref",
			&format!("refs/tags/{tag}"),
			"--deny-self-hosted-runners",
			"--format",
			"json",
		]))?;
		let attestation = System
			.run(&command(&[
				"gh",
				"attestation",
				"verify",
				&downloaded.path().join(name).to_string_lossy(),
				"--repo",
				release::REPO,
				"--signer-workflow",
				&format!("{}/.github/workflows/release.yml", release::REPO),
				"--source-digest",
				&commit,
				"--signer-digest",
				&commit,
				"--source-ref",
				&format!("refs/tags/{tag}"),
				"--deny-self-hosted-runners",
				"--format",
				"json",
			]))
			.map_err(|error| error.to_string())?;
		ensure(
			attestation.status.success(),
			"The recorded attestation does not verify",
		)?;
		fs::write(output_path, attestation.stdout).map_err(|error| error.to_string())?;
	}
	ensure(
		snapshot(runner, tag)? == baseline,
		"Release changed during preparation; refuse stale correction",
	)?;
	println!(
		"Prepared unsigned {tag} notes correction. Five installers, tag and original source SHA remain identical."
	);
	Ok(())
}

fn sign_corrected_manifest(
	root: &Path, directory: &Path, runner: &dyn Runner,
) -> Result<(), String> {
	let private = std::env::var("UPDATE_SIGNING_KEY").unwrap_or_default();
	ensure(!private.is_empty(), "Missing protected UPDATE_SIGNING_KEY")?;
	let after = directory.join("after");
	ensure(
		fs::read_dir(&after)
			.map_err(|error| error.to_string())?
			.filter_map(|entry| entry.ok())
			.all(|entry| entry.file_name() == "update-manifest.json"),
		"Expected only the reviewed unsigned manifest before signing",
	)?;
	let temporary = tempfile::tempdir().map_err(|error| error.to_string())?;
	let key = temporary.path().join("key.pem");
	let signature = temporary.path().join("signature");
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
	let expected_key = hex_bytes(
		&fs::read_to_string(root.join("packaging/update-public-key.hex"))
			.map_err(|error| error.to_string())?
			.trim(),
	)?;
	let prefix = [
		0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
	];
	ensure(
		public
			== prefix
				.iter()
				.chain(expected_key.iter())
				.copied()
				.collect::<Vec<u8>>(),
		"Signing key does not match the embedded updater trust anchor",
	)?;
	let signature_string = signature.to_string_lossy().into_owned();
	successful(command(&[
		"openssl",
		"pkeyutl",
		"-sign",
		"-rawin",
		"-inkey",
		&key_string,
		"-in",
		&after.join("update-manifest.json").to_string_lossy(),
		"-out",
		&signature_string,
	]))?;
	let stored = hex_encode(&fs::read(&signature).map_err(|error| error.to_string())?);
	fs::write(after.join("update-manifest.sig"), format!("{stored}\n"))
		.map_err(|error| error.to_string())?;
	Ok(())
}

fn openssl(runner: &dyn Runner, arguments: &[&str]) -> Result<Vec<u8>, String> {
	let output = runner
		.run(&command(arguments))
		.map_err(|error| error.to_string())?;
	if !output.status.success() {
		return Err(format!("{} failed", arguments.join(" ")));
	}
	Ok(output.stdout)
}

fn successful(process: Vec<String>) -> Result<(), String> {
	let output = System.run(&process).map_err(|error| error.to_string())?;
	if output.status.success() {
		return Ok(());
	}
	Err(format!(
		"{} failed: {}",
		process.join(" "),
		String::from_utf8_lossy(&output.stderr).trim()
	))
}

fn seal(root: &Path, runner: &dyn Runner, directory: &Path) -> Result<(), String> {
	let (baseline, original) = validate_preparation(root, directory)?;
	let tag = baseline
		.pointer("/release/tag_name")
		.and_then(Value::as_str)
		.unwrap_or_default()
		.to_string();
	ensure(
		snapshot(runner, &tag)? == baseline,
		"Release changed before signing",
	)?;
	sign_corrected_manifest(root, directory, runner)?;
	let after = directory.join("after");
	let mut sums: std::collections::BTreeMap<String, String> = original
		.get("assets")
		.and_then(Value::as_array)
		.cloned()
		.unwrap_or_default()
		.iter()
		.map(|asset| {
			(
				asset
					.get("name")
					.and_then(Value::as_str)
					.unwrap_or_default()
					.to_string(),
				asset
					.get("sha256")
					.and_then(Value::as_str)
					.unwrap_or_default()
					.to_string(),
			)
		})
		.collect();
	for name in METADATA {
		sums.insert(name.to_string(), release::sha256(&after.join(name))?);
	}
	let mut text = String::new();
	for name in std::collections::BTreeSet::from_iter(sums.keys().cloned()) {
		text.push_str(&format!("{}  {name}\n", sums[&name]));
	}
	fs::write(after.join("SHA256SUMS"), text).map_err(|error| error.to_string())?;
	verify_signature(root, directory)?;
	println!(
		"Signed the corrected notes only; generated checksums with unchanged installer hashes."
	);
	Ok(())
}

fn verify_published(
	root: &Path, runner: &dyn Runner, directory: &Path, baseline: &Value,
) -> Result<(), String> {
	let tag = baseline
		.pointer("/release/tag_name")
		.and_then(Value::as_str)
		.unwrap_or_default()
		.to_string();
	let current = snapshot(runner, &tag)?;
	ensure(
		current.get("release") == baseline.get("release")
			&& current.get("tag") == baseline.get("tag"),
		"Release or tag identity changed",
	)?;
	for name in METADATA {
		let path = directory.join("after").join(name);
		ensure(
			current
				.pointer(&format!("/assets/{name}/size"))
				.and_then(Value::as_u64)
				== Some(path.metadata().map_err(|error| error.to_string())?.len())
				&& current
					.pointer(&format!("/assets/{name}/digest"))
					.and_then(Value::as_str)
					.unwrap_or_default()
					== format!("sha256:{}", release::sha256(&path)?),
			"Published correction digest mismatch",
		)?;
	}
	for (name, old) in baseline
		.get("assets")
		.and_then(Value::as_object)
		.into_iter()
		.flatten()
	{
		if METADATA.contains(&name.as_str()) {
			continue;
		}
		ensure(
			current.pointer(&format!("/assets/{name}")) == Some(old),
			"Installer asset identity changed",
		)?;
	}
	let temporary = tempfile::tempdir().map_err(|error| error.to_string())?;
	let mut download = command(&[
		"gh",
		"release",
		"download",
		&tag,
		"--repo",
		release::REPO,
		"--dir",
		&temporary.path().to_string_lossy(),
	]);
	for name in METADATA {
		download.push("--pattern".to_string());
		download.push(name.to_string());
	}
	successful(download)?;
	for name in METADATA {
		ensure(
			fs::read(temporary.path().join(name)).map_err(|error| error.to_string())?
				== fs::read(directory.join("after").join(name))
					.map_err(|error| error.to_string())?,
			"Published metadata bytes differ",
		)?;
	}
	verify_signature(root, &temporary.path().to_path_buf())?;
	fs::write(
		directory.join("evidence/published.json"),
		format!(
			"{}\n",
			serde_json::to_string_pretty(&current).map_err(|error| error.to_string())?
		),
	)
	.map_err(|error| error.to_string())?;
	Ok(())
}

fn rollback(
	_root: &Path, runner: &dyn Runner, directory: &Path, baseline: &Value,
) -> Result<(), String> {
	let tag = baseline
		.pointer("/release/tag_name")
		.and_then(Value::as_str)
		.unwrap_or_default()
		.to_string();
	let current = release::release_for_tag(runner, &tag)?;
	let current = current.ok_or_else(|| {
		"Release changed independently; refuse to overwrite another operator's work during recovery".to_string()
	})?;
	let unchanged = [
		"id",
		"tag_name",
		"draft",
		"prerelease",
		"immutable",
		"published_at",
		"name",
		"body",
	]
	.iter()
	.all(|key| {
		current.get(*key)
			== baseline
				.pointer("/release")
				.and_then(|release| release.get(*key))
	});
	ensure(
		unchanged
			&& gh_json(
				runner,
				&format!("repos/{}/git/ref/tags/{tag}", release::REPO),
			)?
			.get("object")
				== baseline.get("tag"),
		"Release changed independently; refuse to overwrite another operator's work during recovery",
	)?;
	let present: std::collections::BTreeMap<String, Value> = current
		.get("assets")
		.and_then(Value::as_array)
		.cloned()
		.unwrap_or_default()
		.iter()
		.map(|asset| {
			(
				asset
					.get("name")
					.and_then(Value::as_str)
					.unwrap_or_default()
					.to_string(),
				asset.clone(),
			)
		})
		.collect();
	for (name, old) in baseline
		.get("assets")
		.and_then(Value::as_object)
		.into_iter()
		.flatten()
	{
		if METADATA.contains(&name.as_str()) {
			let permitted = [
				old.get("digest")
					.and_then(Value::as_str)
					.unwrap_or_default()
					.to_string(),
				format!(
					"sha256:{}",
					release::sha256(&directory.join("after").join(name))?
				),
			];
			ensure(
				present
					.get(name)
					.and_then(|asset| asset.get("digest"))
					.and_then(Value::as_str)
					.is_some_and(|digest| permitted.contains(&digest.to_string())),
				"Metadata changed independently; refuse to overwrite another operator's correction",
			)?;
		} else {
			ensure(
				present.contains_key(name)
					&& present[name]
						.as_object()
						.is_some_and(|fields| old.as_object().is_some_and(|old| old == fields)),
				"Installer changed independently; stop recovery for owner review",
			)?;
		}
	}
	let mut upload = command(&[
		"gh",
		"release",
		"upload",
		&tag,
		"--repo",
		release::REPO,
		"--clobber",
	]);
	for name in METADATA {
		upload.push(
			directory
				.join("before")
				.join(name)
				.to_string_lossy()
				.into_owned(),
		);
	}
	successful(upload)
}

fn publish(root: &Path, runner: &dyn Runner, directory: &Path) -> Result<(), String> {
	let (baseline, original) = validate_preparation(root, directory)?;
	let after = directory.join("after");
	ensure(
		fs::read_dir(&after)
			.map_err(|error| error.to_string())?
			.filter_map(|entry| entry.ok())
			.all(|entry| METADATA.contains(&entry.file_name().to_string_lossy().as_ref())),
		"Only three metadata assets may be uploaded",
	)?;
	verify_signature(root, directory)?;
	let mut expected_sums: std::collections::BTreeMap<String, String> = original
		.get("assets")
		.and_then(Value::as_array)
		.cloned()
		.unwrap_or_default()
		.iter()
		.map(|asset| {
			(
				asset
					.get("name")
					.and_then(Value::as_str)
					.unwrap_or_default()
					.to_string(),
				asset
					.get("sha256")
					.and_then(Value::as_str)
					.unwrap_or_default()
					.to_string(),
			)
		})
		.collect();
	for name in METADATA {
		expected_sums.insert(name.to_string(), release::sha256(&after.join(name))?);
	}
	ensure(
		checksums(&after)? == expected_sums,
		"Corrected checksums must preserve every installer hash",
	)?;
	let tag = baseline
		.pointer("/release/tag_name")
		.and_then(Value::as_str)
		.unwrap_or_default()
		.to_string();
	ensure(
		snapshot(runner, &tag)? == baseline,
		"Release changed before upload; refuse stale correction",
	)?;
	let mut upload = command(&[
		"gh",
		"release",
		"upload",
		&tag,
		"--repo",
		release::REPO,
		"--clobber",
	]);
	for name in METADATA {
		upload.push(after.join(name).to_string_lossy().into_owned());
	}
	if let Err(error) =
		successful(upload).and_then(|()| verify_published(root, runner, directory, &baseline))
	{
		// Restore the original signed set if replacement or verification fails.
		// Download caches may temporarily fail signature checks during replacement.
		rollback(root, runner, directory, &baseline)?;
		return Err(error);
	}
	println!(
		"Corrected {tag} signed notes. Original installer IDs/hashes, tag and publication flags verified unchanged."
	);
	Ok(())
}

/// `cargo run -p xtask -- release-notes <prepare|seal|publish> …`
pub fn cli(args: &[String]) -> ExitCode {
	let failure = |message: &str| -> ExitCode {
		eprintln!("{message}");
		ExitCode::FAILURE
	};
	let root = Path::new(env!("CARGO_MANIFEST_DIR"))
		.parent()
		.expect("the crate lives in the repository root")
		.to_path_buf();
	let runner = System;
	let Some(command) = args.first().map(String::as_str) else {
		return failure("usage: release-notes <prepare|seal|publish> …");
	};
	let result = match command {
		"prepare" => match (args.get(1), args.get(2)) {
			(Some(tag), Some(directory)) => {
				if TAGS.contains(&tag.as_str()) {
					prepare(&root, &runner, tag, Path::new(directory))
				} else {
					Err("This one-time repair is limited to public RC2, RC3 and RC4".to_string())
				}
			}
			_ => Err(format!(
				"usage: release-notes prepare <{}> <directory>",
				TAGS.join("|")
			)),
		},
		"seal" => match args.get(1).map(PathBuf::from) {
			Some(directory) => seal(&root, &runner, &directory),
			None => Err("usage: release-notes seal <directory>".to_string()),
		},
		"publish" => match args.get(1).map(PathBuf::from) {
			Some(directory) => publish(&root, &runner, &directory),
			None => Err("usage: release-notes publish <directory>".to_string()),
		},
		_ => Err("usage: release-notes <prepare|seal|publish> …".to_string()),
	};
	match result {
		Ok(()) => ExitCode::SUCCESS,
		Err(error) => failure(&error),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn baseline_notes() -> String {
		format!("### What's New\n\n- Existing feature.\n\n{OLD_STATUS}\n{OLD_CHANNEL}\n")
	}

	#[test]
	fn notes_correction_preserves_pending_acceptance_and_channel_warning() {
		let before = baseline_notes();
		let after = corrected_notes(&before).expect("the known notes correct");
		assert!(after.contains("- Existing feature."));
		assert!(after.contains("Full native acceptance on every platform remains pending"));
		assert!(after.contains("Automatic\n  updates never downgrade"));
		assert!(!after.contains(OLD_STATUS));
		assert!(!after.contains(OLD_CHANNEL));
		for invalid in [
			after.clone(),
			format!("{before}{OLD_STATUS}"),
			before.replace(OLD_CHANNEL, ""),
			String::new(),
		] {
			assert!(
				corrected_notes(&invalid).is_err(),
				"{invalid:?} must be refused"
			);
		}
	}

	fn manifest(notes: &str) -> Value {
		serde_json::json!({
			"schema": 1, "repository": release::REPO, "version": "0.1.0-rc.4", "tag": "v0.1.0-rc.4",
			"commit": "a".repeat(40),
			"notes": notes,
			"assets": [{"platform": "linux-x64-appimage", "name": "original.AppImage", "size": 123, "sha256": "b".repeat(64)}],
		})
	}

	#[test]
	fn notes_repair_cannot_change_installers_source_version_or_extra_fields() {
		let before = manifest(&format!("{OLD_STATUS}\n{OLD_CHANNEL}"));
		let after = corrected_notes(before.get("notes").and_then(Value::as_str).expect("notes"))
			.expect("the known notes correct");
		let mut expected = before.clone();
		if let Some(object) = expected.as_object_mut() {
			object.insert("notes".to_string(), Value::String(after.clone()));
		}
		only_notes_changed(&before, &expected).expect("a notes-only change passes");
		for change in [
			serde_json::json!({"version": "0.1.0-rc.5"}),
			serde_json::json!({"tag": "v0.1.0-rc.5"}),
			serde_json::json!({"commit": "c".repeat(40)}),
			serde_json::json!({"assets": []}),
			serde_json::json!({"repository": "other/repo"}),
			serde_json::json!({"extra": "field"}),
			serde_json::json!({"notes": format!("{after}New feature")}),
		] {
			let mut changed = expected.clone();
			if let (Some(object), Some(source)) = (changed.as_object_mut(), change.as_object()) {
				for (key, value) in source {
					object.insert(key.clone(), value.clone());
				}
			}
			let error =
				only_notes_changed(&before, &changed).expect_err("a wider change is refused");
			assert!(error.contains("Only the two"), "{error}");
		}
	}
}
