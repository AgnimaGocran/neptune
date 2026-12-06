//! Package a native glibc Linux x64 build as DEB and AppImage. Port of the
//! former `scripts/package-linux.py` with the shared license payload of
//! `scripts/package-common.py`.

pub use crate::release::System;
use crate::release::{self, Runner};
use regex::Regex;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Prefix glob over one directory: enough for every pattern the packager uses.
fn entries_matching(directory: &Path, prefix: &str) -> Vec<PathBuf> {
	let mut entries: Vec<PathBuf> = fs::read_dir(directory)
		.into_iter()
		.flatten()
		.filter_map(|entry| entry.ok())
		.map(|entry| entry.path())
		.filter(|path| {
			path.file_name()
				.is_some_and(|name| name.to_string_lossy().starts_with(prefix))
		})
		.collect();
	entries.sort();
	entries
}

fn ensure(condition: bool, message: &str) -> Result<(), String> {
	if condition {
		Ok(())
	} else {
		Err(message.to_string())
	}
}

fn command(parts: &[&str]) -> Vec<String> {
	parts.iter().map(|part| part.to_string()).collect()
}

fn captured(runner: &dyn Runner, process: &[String]) -> Result<String, String> {
	let output = runner.run(process).map_err(|error| error.to_string())?;
	if !output.status.success() {
		return Err(format!("{} failed", process.join(" ")));
	}
	Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The owning distro package of a bundled library, queried for the merged
/// `/usr` path and its `/lib` alias before rejecting the notice.
pub fn library_package(runner: &dyn Runner, path: &Path) -> Result<String, String> {
	let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
	let mut candidates: Vec<PathBuf> = vec![path.to_path_buf(), resolved];
	candidates.dedup();
	for candidate in candidates {
		let candidate = candidate.to_string_lossy().into_owned();
		let dpkg = runner.run(&command(&["dpkg-query", "-S", &candidate]));
		if let Ok(output) = dpkg {
			if output.status.success() {
				let text = String::from_utf8_lossy(&output.stdout).into_owned();
				return Ok(text
					.split(": ")
					.next()
					.expect("a query answer")
					.split(':')
					.next()
					.expect("a package")
					.to_string());
			}
		}
		let pacman = runner.run(&command(&["pacman", "-Qoq", &candidate]));
		if let Ok(output) = pacman {
			if output.status.success() {
				return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string());
			}
		}
	}
	Err(format!(
		"No installed package owns bundled library {}",
		path.display()
	))
}

/// The pinned CEF distribution, not whatever DLLs are on the machine.
fn cef_runtime(binary_directory: &Path, platform: &str) -> Result<PathBuf, String> {
	let mut candidates = Vec::new();
	if let Ok(configured) = std::env::var("CEF_PATH") {
		let configured = PathBuf::from(configured);
		candidates.push(configured.clone());
		candidates.extend(entries_matching(
			&configured.join("154.0.34"),
			&format!("cef_{platform}_"),
		));
	}
	candidates.extend(
		entries_matching(&binary_directory.join("build"), "cef-dll-sys-")
			.into_iter()
			.map(|directory| directory.join("out"))
			.flat_map(|out| entries_matching(&out, &format!("cef_{platform}_"))),
	);
	for path in candidates {
		let archive = path.join("archive.json");
		if let Ok(text) = fs::read_to_string(&archive)
			&& let Ok(metadata) = serde_json::from_str::<Value>(&text)
			&& metadata
				.get("name")
				.and_then(Value::as_str)
				.is_some_and(|name| name.starts_with("cef_binary_154.0.34+g14c5a08+"))
		{
			return Ok(path);
		}
	}
	Err("Build neptune-browser with the locked CEF distribution before packaging".to_string())
}

fn copy_file(source: &Path, destination: &Path) -> Result<(), String> {
	fs::copy(source, destination)
		.map(|_| ())
		.map_err(|error| error.to_string())
}

fn copy_tree(source: &Path, destination: &Path) -> Result<(), String> {
	fs::create_dir_all(destination).map_err(|error| error.to_string())?;
	for entry in fs::read_dir(source)
		.map_err(|error| error.to_string())?
		.filter_map(|entry| entry.ok())
	{
		let path = entry.path();
		let target = destination.join(entry.file_name());
		if path.is_dir() {
			copy_tree(&path, &target)?;
		} else {
			fs::copy(&path, &target)
				.map(|_| ())
				.map_err(|error| error.to_string())?;
		}
	}
	Ok(())
}

/// The private browser payload: the pinned CEF runtime beside its browser.
pub(crate) fn browser_payload(
	runner: &dyn Runner, binary_directory: &Path, destination: &Path, platform: &str,
) -> Result<(), String> {
	let runtime = cef_runtime(binary_directory, platform)?;
	ensure(
		fs::create_dir(destination).is_ok(),
		"the browser payload directory must be fresh",
	)?;
	if platform == "macos" {
		let framework = runtime.join("Chromium Embedded Framework.framework");
		return copy_tree(
			&framework,
			&destination.join(framework.file_name().expect("a framework name")),
		);
	}
	let mut required: Vec<String> = [
		"icudtl.dat",
		"resources.pak",
		"chrome_100_percent.pak",
		"chrome_200_percent.pak",
		"v8_context_snapshot.bin",
		"CREDITS.html",
	]
	.iter()
	.map(|name| name.to_string())
	.collect();
	if platform == "linux" {
		let linked = captured(
			runner,
			&command(&[
				"readelf",
				"-d",
				&binary_directory.join("neptune-browser").to_string_lossy(),
			]),
		)?;
		let cef = linked.find("[libcef.so]").ok_or_else(|| {
			"Browser ELF must load CEF before libc for Chromium's close interposer".to_string()
		})?;
		let libc = linked.find("[libc.so.6]").ok_or_else(|| {
			"Browser ELF must load CEF before libc for Chromium's close interposer".to_string()
		})?;
		ensure(
			cef < libc,
			"Browser ELF must load CEF before libc for Chromium's close interposer",
		)?;
		required.extend(
			[
				"libcef.so",
				"chrome-sandbox",
				"libvk_swiftshader.so",
				"libvulkan.so.1",
				"vk_swiftshader_icd.json",
			]
			.iter()
			.map(|name| name.to_string()),
		);
		copy_file(
			&binary_directory.join("neptune-browser"),
			&destination.join("neptune-browser"),
		)?;
		#[cfg(unix)]
		{
			use std::os::unix::fs::PermissionsExt;
			fs::set_permissions(
				destination.join("neptune-browser"),
				fs::Permissions::from_mode(0o755),
			)
			.map_err(|error| error.to_string())?;
		}
	} else if platform == "windows" {
		required.extend(
			["libcef.dll", "chrome_elf.dll", "bootstrapc.exe"]
				.iter()
				.map(|name| name.to_string()),
		);
		copy_file(
			&binary_directory.join("neptune_browser.dll"),
			&destination.join("neptune_browser.dll"),
		)?;
		for path in entries_matching(&runtime, "") {
			if let Some(name) = path
				.file_name()
				.map(|name| name.to_string_lossy().into_owned())
				&& !required.contains(&name)
			{
				required.push(name);
			}
		}
	} else {
		return Err("Unknown browser platform".to_string());
	}
	for filename in &required {
		copy_file(&runtime.join(filename), &destination.join(filename))?;
	}
	if platform == "linux" {
		// The minimal CEF archive still carries large, unmapped debug/symbol
		// sections. Keep the downloaded SDK intact, and ship only its runtime
		// code and dynamic exports in the private installer payload.
		successful(command(&[
			"strip",
			"--strip-unneeded",
			&destination.join("libcef.so").to_string_lossy(),
		]))?;
	}
	copy_tree(&runtime.join("locales"), &destination.join("locales"))?;
	copy_file(
		&repo_root().join("packaging/cef-LICENSE.txt"),
		&destination.join("CEF-LICENSE.txt"),
	)
}

pub(crate) fn repo_root() -> PathBuf {
	Path::new(env!("CARGO_MANIFEST_DIR"))
		.parent()
		.expect("the crate lives in the repository root")
		.to_path_buf()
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

/// The license payload shared by native installers.
fn notices(destination: &Path) -> Result<(), String> {
	fs::create_dir_all(destination).map_err(|error| error.to_string())?;
	for filename in ["LICENSE", "config.example.toml"] {
		copy_file(&repo_root().join(filename), &destination.join(filename))?;
	}
	let fonts = destination.join("fonts");
	fs::create_dir(&fonts).map_err(|error| error.to_string())?;
	for path in entries_matching(&repo_root().join("assets/fonts"), "LICENSE") {
		copy_file(&path, &fonts.join(path.file_name().expect("a font notice")))?;
	}
	let themes = destination.join("themes");
	fs::create_dir(&themes).map_err(|error| error.to_string())?;
	for filename in ["LICENSE", "CREDITS.md", "README.md", "source.json"] {
		copy_file(
			&repo_root().join("assets/themes").join(filename),
			&themes.join(filename),
		)?;
	}
	let metadata = captured(
		&System,
		&command(&["cargo", "metadata", "--locked", "--format-version", "1"]),
	)?;
	let metadata: Value = serde_json::from_str(&metadata).map_err(|error| error.to_string())?;
	let packages_list = metadata
		.get("packages")
		.and_then(Value::as_array)
		.cloned()
		.unwrap_or_default();
	let mut packages: Vec<&Value> = packages_list.iter().collect();
	packages.sort_by_key(|package| {
		(
			package
				.get("name")
				.and_then(Value::as_str)
				.unwrap_or_default()
				.to_string(),
			package
				.get("version")
				.and_then(Value::as_str)
				.unwrap_or_default()
				.to_string(),
		)
	});
	let mut output = vec![
		"Bundled iTerm2-Color-Schemes: see themes/ for license, authors and provenance.\n"
			.to_string(),
	];
	for package in packages {
		let name = package
			.get("name")
			.and_then(Value::as_str)
			.unwrap_or_default();
		let version = package
			.get("version")
			.and_then(Value::as_str)
			.unwrap_or_default();
		let license = package
			.get("license")
			.and_then(Value::as_str)
			.unwrap_or("see license file");
		output.push(format!("{name} {version}\nLicense: {license}\n"));
		let root = Path::new(
			package
				.get("manifest_path")
				.and_then(Value::as_str)
				.unwrap_or_default(),
		)
		.parent()
		.expect("a manifest path with a parent")
		.to_path_buf();
		let mut paths: Vec<PathBuf> = Vec::new();
		if let Some(license_file) = package.get("license_file").and_then(Value::as_str) {
			paths.push(root.join(license_file));
		}
		for pattern in ["LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT"] {
			paths.extend(entries_matching(&root, pattern));
		}
		paths.sort();
		paths.dedup();
		for path in paths {
			if path.is_file() {
				let text = fs::read_to_string(&path).unwrap_or_else(|_| {
					String::from_utf8_lossy(&fs::read(&path).unwrap_or_default()).into_owned()
				});
				output.push(format!(
					"\n--- {} ---\n{text}\n",
					path.file_name().expect("a notice file").to_string_lossy()
				));
			}
		}
		output.push("\n".to_string() + &"=".repeat(72) + "\n");
	}
	fs::write(
		destination.join("THIRD-PARTY-NOTICES.txt"),
		output.join("\n"),
	)
	.map_err(|error| error.to_string())
}

/// Bundle the host-independent libraries winit and CEF load at runtime, with
/// their license notices; drivers, glibc and the desktop stack stay on the host.
fn bundle_libraries(runner: &dyn Runner, appdir: &Path) -> Result<(), String> {
	let library_dir = appdir.join("usr/lib");
	fs::create_dir(&library_dir).map_err(|error| error.to_string())?;
	// Platform/graphics drivers and glibc belong to the host, with the GBM,
	// Wayland and xkbcommon libraries those drivers and the keymap load: a
	// newer Mesa does not load against older Wayland copies, and an older
	// xkbcommon cannot read a newer system's keyboard layouts. Bundle the other
	// window libraries winit loads at runtime as well as linked transitive
	// dependencies.
	let exclude = Regex::new(
		r"^(ld-linux|lib(c|m|dl|rt|pthread|resolv|nss_[^.]+)\.so|lib(GL|EGL|GLX|GLdispatch|vulkan|drm|gbm|xkbcommon[a-z0-9-]*|wayland-[a-z]+))",
	)
	.expect("the exclusion pattern");
	let ldconfig = captured(runner, &command(&["/sbin/ldconfig", "-p"]))?;
	let browser = appdir.join("usr/lib/neptune/browser");
	let mut queue = vec![
		appdir.join("usr/bin/neptune"),
		browser.join("neptune-browser"),
		browser.join("libcef.so"),
	];
	for name in [
		"libX11.so.6",
		"libXcursor.so.1",
		"libXi.so.6",
		"libXrandr.so.2",
		"libXinerama.so.1",
	] {
		let found = Regex::new(&format!(
			r"\s{} \(.*x86-64.*\) => (\S+)",
			regex::escape(name)
		))
		.expect("a library pattern")
		.captures(&ldconfig)
		.map(|captures| captures[1].to_string());
		let Some(matched) = found else {
			return Err(format!("Missing runtime library {name}"));
		};
		queue.push(PathBuf::from(matched));
	}
	// NSS opens its own modules at runtime, where ldd cannot see them, and a
	// newer system's modules do not load into this older bundled NSS.
	let nss = Regex::new(r"\slibnss3\.so \(.*x86-64.*\) => (\S+)")
		.expect("the nss pattern")
		.captures(&ldconfig)
		.map(|captures| captures[1].to_string())
		.ok_or_else(|| "Missing runtime library libnss3.so".to_string())?;
	let nss_directory = PathBuf::from(&nss)
		.parent()
		.expect("the nss library has a parent")
		.to_path_buf();
	for name in [
		"libsoftokn3",
		"libfreeblpriv3",
		"libfreebl3",
		"libnssdbm3",
		"libnssckbi",
	] {
		let found = [nss_directory.join("nss"), nss_directory.clone()]
			.iter()
			.map(|directory| directory.join(format!("{name}.so")))
			.find(|path| path.is_file());
		let Some(path) = found else {
			ensure(
				!matches!(name, "libsoftokn3" | "libfreeblpriv3"),
				&format!("Missing NSS module {name}.so"),
			)?;
			continue;
		};
		queue.push(path.clone());
		// FIPS mode verifies each module against the signature beside it.
		let checked = path.with_extension("chk");
		if checked.is_file() {
			let module = format!("{name}.chk");
			fs::copy(&checked, library_dir.join(module)).map_err(|error| error.to_string())?;
		}
	}
	let mut seen = std::collections::BTreeSet::new();
	let copyrights = appdir.join("usr/share/doc/neptune/system-libraries");
	fs::create_dir(&copyrights).map_err(|error| error.to_string())?;
	while let Some(path) = queue.pop() {
		if !seen.insert(path.clone()) {
			continue;
		}
		if path
			.file_name()
			.map(|name| name != "neptune")
			.unwrap_or(false)
			&& !path.starts_with(&browser)
		{
			let resolved = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
			let name = resolved
				.file_name()
				.expect("a resolved library")
				.to_string_lossy()
				.into_owned();
			fs::copy(&resolved, library_dir.join(&name)).map_err(|error| error.to_string())?;
			let owner = library_package(runner, &path)?;
			let debian = Path::new("/usr/share/doc").join(&owner).join("copyright");
			if debian.is_file() {
				copy_file(&debian, &copyrights.join(format!("{owner}.copyright")))?;
			} else {
				// pacman keeps each package's licenses in their own directory.
				let licenses = entries_matching(&Path::new("/usr/share/licenses").join(&owner), "");
				ensure(
					!licenses.is_empty(),
					&format!("Missing bundled library notice for {owner}"),
				)?;
				let directory = copyrights.join(format!("{owner}.licenses"));
				fs::create_dir(&directory).map_err(|error| error.to_string())?;
				for license in licenses {
					copy_file(
						&license,
						&directory.join(license.file_name().expect("a license file")),
					)?;
				}
			}
		}
		let dependencies = captured(runner, &command(&["ldd", &path.to_string_lossy()]))?;
		ensure(
			!dependencies.contains("not found"),
			&format!(
				"Unresolved dependency in {}",
				path.file_name()
					.and_then(|name| name.to_str())
					.unwrap_or_default()
			),
		)?;
		for (name, resolved) in Regex::new(r"\s(\S+) => (/\S+)")
			.expect("the ldd pattern")
			.captures_iter(&dependencies)
			.map(|captures| (captures[1].to_string(), captures[2].to_string()))
		{
			if !exclude.is_match(&name) {
				queue.push(PathBuf::from(resolved));
			}
		}
	}
	Ok(())
}

/// `cargo run -p xtask -- package-linux --version V --binary B
///  --appimagetool T --runtime R [--skip-deb]`
pub fn cli(args: &[String]) -> ExitCode {
	let failure = |message: &str| -> ExitCode {
		eprintln!("{message}");
		ExitCode::FAILURE
	};
	let mut version = String::new();
	let mut binary = None;
	let mut appimagetool = None;
	let mut runtime = None;
	let mut skip_deb = false;
	let mut rest = args.iter();
	while let Some(flag) = rest.next().map(String::as_str) {
		match (flag, rest.next().map(String::as_str)) {
			("--version", Some(value)) => version = value.to_string(),
			("--binary", Some(value)) => binary = Some(PathBuf::from(value)),
			("--appimagetool", Some(value)) => appimagetool = Some(PathBuf::from(value)),
			("--runtime", Some(value)) => runtime = Some(PathBuf::from(value)),
			("--skip-deb", _) => skip_deb = true,
			_ => {
				return failure(
					"usage: package-linux --version V --binary B --appimagetool T --runtime R [--skip-deb]",
				);
			}
		}
	}
	let (Some(binary), Some(appimagetool), Some(runtime)) = (binary, appimagetool, runtime) else {
		return failure(
			"usage: package-linux --version V --binary B --appimagetool T --runtime R [--skip-deb]",
		);
	};
	let runner = System;
	if release::version_info(&version).is_err() {
		return failure("Version must be strict SemVer (without a v prefix)");
	};
	let Ok(names) = release::artifact_names(&version) else {
		return failure("Version must be strict SemVer (without a v prefix)");
	};
	let name = |platform: &str| -> String {
		names
			.iter()
			.find(|(platform_name, _)| platform_name == platform)
			.map(|(_, name)| name.clone())
			.expect("the requested platform is packaged")
	};
	let root = repo_root();
	let dist = root.join("dist");
	fs::create_dir(&dist).ok();
	let stage = root.join("package/linux");
	fs::create_dir_all(stage.join("usr/bin"))
		.map_err(|error| error.to_string())
		.unwrap();
	if copy_file(&binary, &stage.join("usr/bin/neptune")).is_err() {
		return failure(&format!(
			"cannot copy the desktop binary {}",
			binary.display()
		));
	}
	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;
		fs::set_permissions(
			stage.join("usr/bin/neptune"),
			fs::Permissions::from_mode(0o755),
		)
		.map_err(|error| error.to_string())
		.unwrap();
	}
	if let Err(error) = browser_payload(
		&runner,
		binary.parent().expect("a binary directory"),
		&stage.join("usr/lib/neptune/browser"),
		"linux",
	) {
		return failure(&error);
	}
	// dpkg-deb installs this root-owned helper; AppImage uses user namespaces.
	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;
		fs::set_permissions(
			stage.join("usr/lib/neptune/browser/chrome-sandbox"),
			fs::Permissions::from_mode(0o4755),
		)
		.map_err(|error| error.to_string())
		.unwrap();
	}
	let desktop = stage.join("usr/share/applications/rs.neptune.terminal.desktop");
	fs::create_dir_all(desktop.parent().expect("a desktop directory"))
		.map_err(|error| error.to_string())
		.unwrap();
	if copy_file(&root.join("packaging/neptune.desktop"), &desktop).is_err() {
		return failure("cannot copy the desktop entry");
	}
	for size in [16, 24, 32, 48, 64, 128, 256, 512] {
		let icon = stage.join(format!(
			"usr/share/icons/hicolor/{size}x{size}/apps/neptune.png"
		));
		fs::create_dir_all(icon.parent().expect("an icon directory"))
			.map_err(|error| error.to_string())
			.unwrap();
		if copy_file(
			&root.join(format!("assets/icons/neptune-{size}.png")),
			&icon,
		)
		.is_err()
		{
			return failure(&format!("cannot copy the {size}px icon"));
		}
	}
	if let Err(error) = notices(&stage.join("usr/share/doc/neptune")) {
		return failure(&error);
	}
	if !skip_deb {
		let control = stage.join("DEBIAN");
		fs::create_dir(&control)
			.map_err(|error| error.to_string())
			.unwrap();
		// Debian sorts ~ prereleases below the stable version; SemVer build metadata
		// is represented as a Debian revision without changing executable version.
		let Ok(parts) = release::semver_parts(&version) else {
			return failure("Version must be strict SemVer (without a v prefix)");
		};
		let mut deb_version = parts.numbers.join(".");
		if let Some(prerelease) = &parts.prerelease {
			deb_version.push('~');
			deb_version.push_str(prerelease);
		}
		if let Some(build) = &parts.build {
			deb_version.push('+');
			deb_version.push_str(build);
		}
		let mut installed = 0u64;
		for entry in walk(&stage) {
			installed += entry.metadata().map(|metadata| metadata.len()).unwrap_or(0);
		}
		let control_text = format!(
			"Package: neptune\nVersion: {deb_version}\nSection: utils\nPriority: optional\nArchitecture: amd64\nMaintainer: Neptune maintainers <maintainers@neptune.rs>\nHomepage: https://neptune.rs\nInstalled-Size: {}\nDepends: libc6 (>= 2.35), libgcc-s1, libstdc++6, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-cursor0, libwayland-egl1, libx11-6, libxcursor1, libxi6, libxrandr2, libxinerama1, libegl1, libvulkan1, libnss3, libnspr4, libatk1.0-0, libatk-bridge2.0-0, libcups2, libxcomposite1, libxdamage1, libxfixes3, libgbm1, libpango-1.0-0, libcairo2, libasound2\nDescription: Native GPU terminal for focused work\n Independent PTY shells and persistent workspace organization.\n",
			installed / 1024
		);
		if fs::write(control.join("control"), control_text).is_err() {
			return failure("cannot write the Debian control file");
		}
		if let Err(error) = successful(command(&[
			"dpkg-deb",
			"--root-owner-group",
			"--build",
			&stage.to_string_lossy(),
			&dist.join(name("linux-x64-deb")).to_string_lossy(),
		])) {
			return failure(&error);
		}
		fs::remove_dir_all(control)
			.map_err(|error| error.to_string())
			.unwrap();
	}
	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;
		fs::set_permissions(
			stage.join("usr/lib/neptune/browser/chrome-sandbox"),
			fs::Permissions::from_mode(0o755),
		)
		.map_err(|error| error.to_string())
		.unwrap();
	}
	if copy_file(&desktop, &stage.join("neptune.desktop")).is_err()
		|| copy_file(
			&root.join("assets/icons/neptune-256.png"),
			&stage.join("neptune.png"),
		)
		.is_err()
	{
		return failure("cannot copy the AppImage desktop entry");
	}
	#[cfg(unix)]
	{
		std::os::unix::fs::symlink("neptune.png", stage.join(".DirIcon"))
			.map_err(|error| error.to_string())
			.unwrap();
	}
	let apprun = stage.join("AppRun");
	// readlink -f resolves a symlink to AppRun, so an extracted AppDir can be
	// launched through one; the AppImage runtime hands over its mount path.
	fs::write(
		&apprun,
		"#!/bin/sh\nAPPDIR=\"$(CDPATH= cd -- \"$(dirname -- \"$(readlink -f -- \"$0\")\")\" && pwd)\"\nexport LD_LIBRARY_PATH=\"$APPDIR/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}\"\nexec \"$APPDIR/usr/bin/neptune\" \"$@\"\n",
	)
	.map_err(|error| error.to_string()).unwrap();
	#[cfg(unix)]
	{
		use std::os::unix::fs::PermissionsExt;
		fs::set_permissions(&apprun, fs::Permissions::from_mode(0o755))
			.map_err(|error| error.to_string())
			.unwrap();
	}
	if let Err(error) = bundle_libraries(&runner, &stage) {
		return failure(&error);
	}
	// AppImage type2 runtime is MIT; include its pinned license with the payload.
	if copy_file(
		&root.join("packaging/appimage-runtime-LICENSE"),
		&stage.join("usr/share/doc/neptune/AppImage-runtime-LICENSE"),
	)
	.is_err()
	{
		return failure("cannot copy the AppImage runtime license");
	}
	let appimagetool = appimagetool
		.canonicalize()
		.unwrap_or_else(|_| appimagetool.clone());
	let appimage_runtime = runtime.canonicalize().unwrap_or_else(|_| runtime.clone());
	let environment = |process: &mut std::process::Command| {
		process
			.env("ARCH", "x86_64")
			.env("APPIMAGE_EXTRACT_AND_RUN", "1");
	};
	let mut process = std::process::Command::new(appimagetool.to_string_lossy().into_owned());
	process
		.args(["--runtime-file", &appimage_runtime.to_string_lossy()])
		.args(["--mksquashfs-opt", "-processors"])
		.args(["--mksquashfs-opt", "2"])
		.arg(&stage)
		.arg(dist.join(name("linux-x64-appimage")));
	environment(&mut process);
	let output = match process.output() {
		Ok(output) => output,
		Err(error) => return failure(&format!("appimagetool failed: {error}")),
	};
	if output.status.success() {
		ExitCode::SUCCESS
	} else {
		failure(&format!(
			"appimagetool failed: {}",
			String::from_utf8_lossy(&output.stderr).trim()
		))
	}
}

fn walk(directory: &Path) -> Vec<PathBuf> {
	let mut files = Vec::new();
	let mut stack = vec![directory.to_path_buf()];
	while let Some(directory) = stack.pop() {
		let mut entries: Vec<PathBuf> = fs::read_dir(&directory)
			.into_iter()
			.flatten()
			.filter_map(|entry| entry.ok())
			.map(|entry| entry.path())
			.collect();
		entries.sort();
		for path in entries {
			if path.is_dir() {
				stack.push(path);
			} else {
				files.push(path);
			}
		}
	}
	files
}

#[cfg(test)]
mod tests {
	use super::*;

	struct Scripted {
		pacman: Option<&'static str>,
		dpkg: Option<&'static str>,
	}

	impl Runner for Scripted {
		fn run(&self, command: &[String]) -> std::io::Result<std::process::Output> {
			let answered = match command[0].as_str() {
				"dpkg-query" => self.dpkg,
				"pacman" => self.pacman,
				_ => None,
			};
			let success = answered.is_some();
			Ok(std::process::Output {
				status: {
					#[cfg(unix)]
					{
						std::os::unix::process::ExitStatusExt::from_raw(i32::from(!success))
					}
					#[cfg(windows)]
					{
						std::os::windows::process::ExitStatusExt::from_raw(u32::from(!success))
					}
				},
				stdout: answered.unwrap_or_default().as_bytes().to_vec(),
				stderr: Vec::new(),
			})
		}
	}

	#[test]
	fn library_notice_lookup_handles_merged_usr_aliases() {
		let runner = Scripted {
			dpkg: Some("libxinerama1:amd64: /usr/lib/x86_64-linux-gnu/libXinerama.so.1.0.0\n"),
			pacman: None,
		};
		let owner =
			library_package(&runner, Path::new("/lib/libXinerama.so.1")).expect("dpkg answers");
		assert_eq!(owner, "libxinerama1");
		let runner = Scripted {
			dpkg: None,
			pacman: Some("libxinerama\n"),
		};
		let owner =
			library_package(&runner, Path::new("/lib/libXinerama.so.1")).expect("pacman answers");
		assert_eq!(owner, "libxinerama");
		let runner = Scripted {
			dpkg: None,
			pacman: None,
		};
		let error = library_package(&runner, Path::new("/lib/libXinerama.so.1"))
			.expect_err("an unowned library is refused");
		assert!(error.contains("No installed package owns"), "{error}");
	}
}
