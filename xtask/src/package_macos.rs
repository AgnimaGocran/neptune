//! Wrap a built macOS executable in Neptune.app with its Finder/Dock icon.
//! Port of the former `scripts/package-macos.py`.

use crate::package::{System, browser_payload, repo_root};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// A tiny plist writer: string and boolean values, keys sorted, as
/// `plistlib.dump` with its default `sort_keys=True`.
fn write_plist(path: &Path, entries: &[(&str, Value)]) -> std::io::Result<()> {
	fn escape(text: &str) -> String {
		text.replace('&', "&amp;")
			.replace('<', "&lt;")
			.replace('>', "&gt;")
			.replace('"', "&quot;")
	}
	let mut sorted = entries.to_vec();
	sorted.sort_by_key(|(key, _)| key.to_string());
	let mut text = String::from(
		"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n",
	);
	for (key, value) in sorted {
		text.push_str(&format!("\t<key>{}</key>\n", escape(key)));
		let rendered = match value {
			Value::Bool(true) => "\t<true/>\n".to_string(),
			Value::Bool(false) => "\t<false/>\n".to_string(),
			Value::String(text) => format!("\t<string>{}</string>\n", escape(&text)),
			other => format!("\t<string>{}</string>\n", escape(&other.to_string())),
		};
		text.push_str(&rendered);
	}
	text.push_str("</dict>\n</plist>\n");
	fs::write(path, text)
}

fn string_entry(value: Value) -> Value {
	Value::String(value.as_str().unwrap_or_default().to_string())
}

/// Build `Neptune.app` from the desktop binary, its browser payload and the
/// five browser helpers, with the Finder/Dock icon.
pub fn build_app(root: &Path, binary: &Path, output: &Path) -> Result<(), String> {
	ensure(binary.is_file(), "Build the macOS neptune binary first")?;
	ensure(
		!output.exists(),
		"Output already exists; choose a fresh --output directory",
	)?;
	let contents = output.join("Contents");
	fs::create_dir_all(contents.join("MacOS")).map_err(|error| error.to_string())?;
	fs::create_dir(contents.join("Resources")).map_err(|error| error.to_string())?;
	let executable = contents.join("MacOS/neptune");
	fs::copy(binary, &executable).map_err(|error| error.to_string())?;
	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;
		let mut permissions = fs::metadata(&executable)
			.map_err(|error| error.to_string())?
			.permissions();
		permissions.set_mode(permissions.mode() | 0o111);
		fs::set_permissions(&executable, permissions).map_err(|error| error.to_string())?;
	}
	fs::copy(
		binary
			.parent()
			.expect("a binary directory")
			.join("neptune-browser"),
		contents.join("MacOS/neptune-browser"),
	)
	.map_err(|error| error.to_string())?;
	browser_payload(
		&System,
		binary.parent().expect("a binary directory"),
		&contents.join("Frameworks"),
		"macos",
	)?;
	let frameworks = contents.join("Frameworks");
	for suffix in ["", " (Renderer)", " (GPU)", " (Plugin)", " (Alerts)"] {
		let name = format!("Neptune Browser Helper{suffix}");
		let helper = frameworks.join(format!("{name}.app")).join("Contents");
		fs::create_dir_all(helper.join("MacOS")).map_err(|error| error.to_string())?;
		fs::copy(
			binary
				.parent()
				.expect("a binary directory")
				.join("neptune-browser"),
			helper.join("MacOS").join(&name),
		)
		.map_err(|error| error.to_string())?;
		let identifier = format!(
			"rs.neptune.browser.helper{}",
			suffix
				.replace(' ', "")
				.replace('(', ".")
				.replace(')', "")
				.to_lowercase()
		);
		write_plist(
			&helper.join("Info.plist"),
			&[
				("CFBundleIdentifier", string_entry(Value::from(identifier))),
				("CFBundleName", string_entry(Value::from(name.clone()))),
				("CFBundleExecutable", string_entry(Value::from(name))),
				("CFBundlePackageType", string_entry(Value::from("APPL"))),
				("LSUIElement", Value::Bool(true)),
			],
		)
		.map_err(|error| error.to_string())?;
	}
	fs::copy(
		root.join("packaging/cef-LICENSE.txt"),
		contents.join("Resources/CEF-LICENSE.txt"),
	)
	.map_err(|error| error.to_string())?;
	fs::copy(
		root.join("assets/icons/neptune.icns"),
		contents.join("Resources/neptune.icns"),
	)
	.map_err(|error| error.to_string())?;
	let manifest: Value = toml::from_str(
		&fs::read_to_string(root.join("Cargo.toml")).map_err(|error| error.to_string())?,
	)
	.map_err(|error| error.to_string())?;
	let version = manifest
		.get("package")
		.and_then(|package| package.get("version"))
		.and_then(Value::as_str)
		.unwrap_or_default()
		.to_string();
	// Apple requires numeric bundle versions. Full SemVer remains in the binary,
	// release tag, DMG filename and authenticated update metadata.
	let bundle_version = version
		.split('-')
		.next()
		.expect("a version")
		.split('+')
		.next()
		.expect("a version");
	let info = [
		(
			"CFBundleInfoDictionaryVersion",
			string_entry(Value::from("6.0")),
		),
		(
			"CFBundleIdentifier",
			string_entry(Value::from("rs.neptune.terminal")),
		),
		("CFBundleName", string_entry(Value::from("Neptune"))),
		("CFBundleDisplayName", string_entry(Value::from("Neptune"))),
		("CFBundleExecutable", string_entry(Value::from("neptune"))),
		(
			"CFBundleIconFile",
			string_entry(Value::from("neptune.icns")),
		),
		("CFBundlePackageType", string_entry(Value::from("APPL"))),
		(
			"CFBundleShortVersionString",
			string_entry(Value::from(bundle_version)),
		),
		("CFBundleVersion", string_entry(Value::from(bundle_version))),
		(
			"LSApplicationCategoryType",
			string_entry(Value::from("public.app-category.developer-tools")),
		),
		("NSHighResolutionCapable", Value::Bool(true)),
	];
	write_plist(&contents.join("Info.plist"), &info).map_err(|error| error.to_string())?;
	fs::write(contents.join("PkgInfo"), b"APPL????").map_err(|error| error.to_string())?;
	Ok(())
}

fn ensure(condition: bool, message: &str) -> Result<(), String> {
	if condition {
		Ok(())
	} else {
		Err(message.to_string())
	}
}

/// `cargo run -p xtask -- package-macos [--binary B] [--output O]`
pub fn cli(args: &[String]) -> ExitCode {
	let mut binary = repo_root().join("target/release/neptune");
	let mut output = repo_root().join("target/release/Neptune.app");
	let mut rest = args.iter();
	while let Some(flag) = rest.next().map(String::as_str) {
		match (flag, rest.next().map(PathBuf::from)) {
			("--binary", Some(value)) => binary = value,
			("--output", Some(value)) => output = value,
			_ => {
				eprintln!("usage: package-macos [--binary B] [--output O]");
				return ExitCode::FAILURE;
			}
		}
	}
	let root = repo_root();
	match build_app(&root, &binary, &output) {
		Ok(()) => ExitCode::SUCCESS,
		Err(error) => {
			eprintln!("{error}");
			ExitCode::FAILURE
		}
	}
}
