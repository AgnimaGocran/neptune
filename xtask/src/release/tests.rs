//! Ported regression cases of the former `scripts/test_release.py`.
//! External `gh` calls are scripted through `FakeRunner`; `openssl` runs for real.

use super::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

/// Scripted `gh`: one JSON page per `gh api …?per_page=` call, everything
/// else succeeds unless flagged. Every command is recorded.
pub struct FakeRunner {
	pages: RefCell<VecDeque<String>>,
	pub fail_api: bool,
	pub fail_upload_first: bool,
	uploads_failed: Cell<bool>,
	calls: RefCell<Vec<Vec<String>>>,
}

impl FakeRunner {
	pub fn new(pages: &[&str]) -> Self {
		Self {
			pages: RefCell::new(pages.iter().map(|page| page.to_string()).collect()),
			fail_api: false,
			fail_upload_first: false,
			uploads_failed: Cell::new(false),
			calls: RefCell::new(Vec::new()),
		}
	}

	pub fn calls(&self) -> Vec<Vec<String>> {
		self.calls.borrow().clone()
	}
}

fn status(success: bool) -> std::process::ExitStatus {
	#[cfg(unix)]
	{
		std::os::unix::process::ExitStatusExt::from_raw(i32::from(!success))
	}
	#[cfg(windows)]
	{
		std::os::windows::process::ExitStatusExt::from_raw(u32::from(!success))
	}
}

impl Runner for FakeRunner {
	fn run(&self, command: &[String]) -> std::io::Result<std::process::Output> {
		self.calls.borrow_mut().push(command.to_vec());
		let listing = command.len() > 2 && command[2].contains("?per_page=");
		let (success, stdout) = if command[0] == "gh" && command[1] == "api" {
			if self.fail_api {
				(false, String::new())
			} else if listing {
				let page = self
					.pages
					.borrow_mut()
					.pop_front()
					.unwrap_or_else(|| "[]".to_string());
				(true, page)
			} else {
				(true, String::new())
			}
		} else if named(command, "upload")
			&& self.fail_upload_first
			&& !self.uploads_failed.replace(true)
		{
			(false, String::new())
		} else {
			(true, String::new())
		};
		Ok(std::process::Output {
			status: status(success),
			stdout: stdout.into_bytes(),
			stderr: Vec::new(),
		})
	}
}

fn prepared_root(base: &Path, version: &str) -> PathBuf {
	let root = base.join("root");
	fs::create_dir_all(root.join("packaging")).expect("packaging directory");
	fs::write(
		root.join("packaging/update-public-key.hex"),
		"11".repeat(32),
	)
	.expect("key file");
	fs::write(
		root.join("Cargo.toml"),
		"[package]\nname = \"neptune-terminal\"\nversion = \"0.1.0\"\n",
	)
	.expect("manifest");
	fs::write(
		root.join("Cargo.lock"),
		"version = 4\n[[package]]\nname = \"neptune-terminal\"\nversion = \"0.1.0\"\n",
	)
	.expect("lock");
	fs::write(
		root.join("CHANGELOG.md"),
		"# Changelog\n\n## [Unreleased]\n\n### What's New\n\n- Better terminal startup.\n",
	)
	.expect("changelog");
	prepare(&root, version).expect("preparation");
	root
}

/// Generates an Ed25519 key pair: private PEM text and public PEM path.
fn sign_key(root: &Path) -> (String, PathBuf) {
	let private = root.join("private.pem");
	let public = root.join("public.pem");
	let private_ref = private.to_string_lossy().into_owned();
	successful(
		&System,
		&[
			"openssl",
			"genpkey",
			"-algorithm",
			"ED25519",
			"-out",
			&private_ref,
		],
	)
	.expect("openssl generates a key");
	let der = openssl(
		&System,
		&[
			"openssl",
			"pkey",
			"-in",
			&private_ref,
			"-pubout",
			"-outform",
			"DER",
		],
	)
	.expect("public key");
	fs::write(
		root.join("packaging/update-public-key.hex"),
		hex_encode(&der[der.len() - 32..]),
	)
	.expect("public key written");
	let public_ref = public.to_string_lossy().into_owned();
	successful(
		&System,
		&[
			"openssl",
			"pkey",
			"-in",
			&private_ref,
			"-pubout",
			"-out",
			&public_ref,
		],
	)
	.expect("public pem");
	(fs::read_to_string(&private).expect("private pem"), public)
}

#[test]
fn semver_classification_and_names() {
	for (version, prerelease) in [
		("0.1.0", false),
		("0.2.0-beta.1", true),
		("0.2.0-rc.1+build.5", true),
		("0.2.0+build.5", false),
	] {
		assert_eq!(version_info(version).expect("valid version"), prerelease);
		let names: Vec<String> = artifact_names(version)
			.expect("valid version")
			.into_iter()
			.map(|(_, name)| name)
			.collect();
		let expected = [
			"macos-arm64.dmg",
			"macos-x64.dmg",
			"windows-x64.exe",
			"linux-x64.AppImage",
			"linux-x64.deb",
		]
		.map(|suffix| format!("Neptune-{version}-{suffix}"));
		assert_eq!(names.len(), expected.len());
		assert!(
			names.iter().all(|name| expected.contains(name)),
			"{names:?}"
		);
	}
	for version in [
		"v0.1.0",
		"01.2.3",
		"0.1",
		"0.1.0-",
		"0.1.0-beta.01",
		"0.1.0+",
		"0.1.0-a..b",
		"0.1.0\n",
		"65536.0.0",
	] {
		assert!(
			version_info(version).is_err(),
			"{version:?} must be rejected"
		);
	}
}

#[test]
fn prepare_validate_and_single_notes_source() {
	let directory = tempfile::tempdir().expect("temporary directory");
	let root = prepared_root(directory.path(), "0.2.0-beta.1");
	assert_eq!(
		validate(&root, "v0.2.0-beta.1").expect("validation"),
		("0.2.0-beta.1".to_string(), true)
	);
	assert_eq!(
		notes(&root, "0.2.0-beta.1").expect("notes"),
		"### What's New\n\n- Better terminal startup.\n"
	);
	assert!(
		fs::read_to_string(root.join("CHANGELOG.md"))
			.expect("changelog")
			.contains("## [Unreleased]")
	);
	assert!(validate(&root, "v0.2.0").is_err());
	assert!(prepare(&root, "0.2.0-beta.1").is_err());
	let lock = root.join("Cargo.lock");
	let restored = fs::read_to_string(&lock)
		.expect("lock")
		.replace("0.2.0-beta.1", "0.1.0");
	fs::write(&lock, restored).expect("lock written");
	assert!(validate(&root, "v0.2.0-beta.1").is_err());
}

#[test]
fn incomplete_release_cannot_generate_manifest() {
	let directory = tempfile::tempdir().expect("temporary directory");
	let error = manifest(
		directory.path(),
		"0.2.0",
		directory.path(),
		&"a".repeat(40),
		&System,
	)
	.expect_err("an empty dist is refused");
	assert!(error.contains("incomplete"), "{error}");
}

#[test]
fn signed_manifest_and_checksums_match_exact_final_bytes() {
	let directory = tempfile::tempdir().expect("temporary directory");
	let root = prepared_root(directory.path(), "0.2.0");
	let dist = root.join("dist");
	fs::create_dir(&dist).expect("dist");
	for (_, name) in artifact_names("0.2.0").expect("valid version") {
		fs::write(dist.join(&name), b"final installer bytes").expect("artifact");
	}
	let (private, public_pem) = sign_key(&root);
	// The signing secret comes from the protected environment by design.
	// SAFETY: these tests do not read other environment variables.
	unsafe { std::env::set_var("UPDATE_SIGNING_KEY", &private) };
	manifest(&root, "0.2.0", &dist, &"a".repeat(40), &System).expect("manifest");
	unsafe { std::env::remove_var("UPDATE_SIGNING_KEY") };
	let payload: serde_json::Value = serde_json::from_str(
		&fs::read_to_string(dist.join("update-manifest.json")).expect("manifest"),
	)
	.expect("manifest parses");
	assert_eq!(
		payload.get("version").and_then(serde_json::Value::as_str),
		Some("0.2.0")
	);
	for asset in payload
		.get("assets")
		.and_then(serde_json::Value::as_array)
		.expect("assets")
	{
		let name = asset
			.get("name")
			.and_then(serde_json::Value::as_str)
			.expect("name");
		assert_eq!(
			asset.get("sha256").and_then(serde_json::Value::as_str),
			Some(sha256(&dist.join(name)).expect("digest").as_str())
		);
		assert_eq!(
			asset.get("size").and_then(serde_json::Value::as_u64),
			Some("final installer bytes".len() as u64)
		);
	}
	for line in fs::read_to_string(dist.join("SHA256SUMS"))
		.expect("sums")
		.lines()
	{
		let (digest, name) = line.split_once("  ").expect("a sums line");
		assert_eq!(digest, sha256(&dist.join(name)).expect("digest"));
	}
	let signature = directory.path().join("raw.sig");
	fs::write(
		&signature,
		hex_decode(
			fs::read_to_string(dist.join("update-manifest.sig"))
				.expect("signature")
				.trim(),
		)
		.expect("hex signature"),
	)
	.expect("signature written");
	successful(
		&System,
		&[
			"openssl",
			"pkeyutl",
			"-verify",
			"-pubin",
			"-inkey",
			public_pem.to_string_lossy().as_ref(),
			"-rawin",
			"-in",
			dist.join("update-manifest.json").to_string_lossy().as_ref(),
			"-sigfile",
			signature.to_string_lossy().as_ref(),
		],
	)
	.expect("the stored signature verifies against the generated key");
}

#[test]
fn published_release_rerun_never_mutates_public_assets() {
	let directory = tempfile::tempdir().expect("temporary directory");
	let root = prepared_root(directory.path(), "0.2.0");
	let runner =
		FakeRunner::new(
			&[&serde_json::json!([{"tag_name": "v0.2.0", "draft": false}]).to_string()],
		);
	let error = stage(&root, "v0.2.0", Path::new("dist"), &runner)
		.expect_err("a published release is refused");
	assert!(error.contains("already published"), "{error}");
	assert_eq!(runner.calls().len(), 1);
}

#[test]
fn release_lookup_errors_fail_closed() {
	let directory = tempfile::tempdir().expect("temporary directory");
	let root = prepared_root(directory.path(), "0.2.0");
	let mut runner = FakeRunner::new(&[]);
	runner.fail_api = true;
	let error = stage(&root, "v0.2.0", Path::new("dist"), &runner)
		.expect_err("an unknown release state is refused");
	assert!(error.contains("safely determine"), "{error}");
	assert_eq!(runner.calls().len(), 1);
}

#[test]
fn upload_failure_remains_a_private_draft() {
	let directory = tempfile::tempdir().expect("temporary directory");
	let root = prepared_root(directory.path(), "0.2.0");
	let dist = root.join("dist");
	fs::create_dir(&dist).expect("dist");
	fs::write(dist.join("asset"), b"installer").expect("asset");
	let mut runner = FakeRunner::new(&["[]"]);
	runner.fail_upload_first = true;
	assert!(stage(&root, "v0.2.0", &dist, &runner).is_err());
	let mut commands = runner.calls();
	commands.retain(|process| named(process, "create") || named(process, "edit"));
	assert!(!commands.is_empty());
	assert!(
		commands
			.iter()
			.all(|process| process.iter().any(|part| part == "--draft"))
	);
	assert!(
		!commands
			.iter()
			.any(|process| process.iter().any(|part| part == "--draft=false"))
	);
}

#[test]
fn completed_draft_gets_changelog_notes_only_after_all_uploads() {
	let directory = tempfile::tempdir().expect("temporary directory");
	let root = prepared_root(directory.path(), "0.2.0-beta.1");
	let notes_path = root.join("release-notes.md");
	fs::write(&notes_path, notes(&root, "0.2.0-beta.1").expect("notes")).expect("notes file");
	let dist = root.join("dist");
	fs::create_dir(&dist).expect("dist");
	let mut names: Vec<String> = artifact_names("0.2.0-beta.1")
		.expect("valid version")
		.into_iter()
		.map(|(_, name)| name)
		.collect();
	names.push("SHA256SUMS".into());
	names.push("update-manifest.json".into());
	names.push("update-manifest.sig".into());
	for name in &names {
		fs::write(dist.join(name), b"fixture").expect("fixture file");
	}
	let complete = serde_json::json!([{
		"tag_name": "v0.2.0-beta.1",
		"draft": true,
		"assets": names.iter().map(|name| serde_json::json!({"name": name})).collect::<Vec<_>>(),
	}])
	.to_string();
	let runner = FakeRunner::new(&["[]", complete.as_str()]);
	stage(&root, "v0.2.0-beta.1", &dist, &runner).expect("staging");
	let calls = runner.calls();
	let upload = calls
		.iter()
		.position(|process| named(process, "upload"))
		.expect("an upload happened");
	assert!(
		calls[1..upload]
			.iter()
			.all(|process| process.iter().any(|part| part.contains("INCOMPLETE")))
	);
	let last = calls.last().expect("the final edit");
	assert!(last.iter().any(|part| part == "--draft"));
	assert!(last.iter().any(|part| part == "--prerelease=true"));
	assert_eq!(
		&last[last.len() - 2..],
		&[
			"--notes-file".to_string(),
			notes_path.to_string_lossy().into_owned()
		]
	);
	assert!(
		!calls
			.iter()
			.any(|process| process.iter().any(|part| part == "--draft=false"))
	);
}

#[test]
fn draft_lookup_paginates_and_rejects_ambiguous_tags() {
	let first: Vec<String> = (0..100)
		.map(|index| format!("{{\"tag_name\":\"v1.0.{index}\",\"draft\":false}}"))
		.collect();
	let runner = FakeRunner::new(&[
		&format!("[{}]", first.join(",")),
		&serde_json::json!([{"tag_name": "v0.2.0", "draft": true, "assets": []}]).to_string(),
	]);
	let found = release_for_tag(&runner, "v0.2.0")
		.expect("a draft is found")
		.expect("found");
	assert_eq!(
		found.get("tag_name").and_then(serde_json::Value::as_str),
		Some("v0.2.0")
	);
	let calls = runner.calls();
	let second = calls
		.iter()
		.filter(|process| {
			process
				.get(2)
				.is_some_and(|argument| argument.contains("page="))
		})
		.nth(1)
		.expect("a second page");
	assert!(second[2].contains("page=2"), "{}", second[2]);
	let ambiguous = FakeRunner::new(&[&serde_json::json!([
		{"tag_name": "v0.2.0", "draft": true, "assets": []},
		{"tag_name": "v0.2.0", "draft": true, "assets": []},
	])
	.to_string()]);
	let error = release_for_tag(&ambiguous, "v0.2.0").expect_err("two drafts are ambiguous");
	assert!(error.contains("Ambiguous"), "{error}");
}

#[test]
fn existing_private_draft_replaces_stale_assets_without_publishing() {
	let directory = tempfile::tempdir().expect("temporary directory");
	let root = prepared_root(directory.path(), "0.2.0");
	let dist = root.join("dist");
	fs::create_dir(&dist).expect("dist");
	fs::write(dist.join("asset"), b"installer").expect("asset");
	let runner = FakeRunner::new(&[
		&serde_json::json!([{"tag_name": "v0.2.0", "draft": true, "assets": [{"id": 7, "name": "stale"}]}]).to_string(),
		&serde_json::json!([{"tag_name": "v0.2.0", "draft": true, "assets": [{"name": "asset"}]}]).to_string(),
	]);
	stage(&root, "v0.2.0", &dist, &runner).expect("staging");
	let calls = runner.calls();
	assert!(!calls.iter().any(|process| named(process, "create")));
	assert!(calls.contains(&command(&[
		"gh",
		"api",
		"--method",
		"DELETE",
		"repos/zevem/neptune/releases/assets/7"
	])));
	let edits: Vec<_> = calls
		.iter()
		.filter(|process| named(process, "edit"))
		.collect();
	assert_eq!(edits.len(), 2);
	assert!(
		edits
			.iter()
			.all(|process| process.iter().any(|part| part == "--draft"))
	);
	assert!(
		edits[0]
			.iter()
			.any(|part| part.contains("INCOMPLETE Neptune 0.2.0"))
	);
	assert!(edits[1].iter().any(|part| part.contains("Neptune 0.2.0")));
}
