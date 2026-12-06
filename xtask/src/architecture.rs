//! Enforceable ownership boundaries: pure model, sealed backend, snapshot-only
//! renderer. Port of the former `scripts/check-architecture.py`.

use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Comment and string contents become spaces, so pattern matches carry the
/// line numbers of the original source.
fn rust_code(source: &str) -> String {
	#[derive(PartialEq)]
	enum State {
		Code,
		Line,
		Block,
		Text,
	}
	let mut out = String::with_capacity(source.len());
	let mut state = State::Code;
	let mut chars = source.chars().peekable();
	while let Some(c) = chars.next() {
		match state {
			State::Code => match c {
				'/' => match chars.peek() {
					Some('/') => {
						chars.next();
						state = State::Line;
						out.push_str("  ");
					}
					Some('*') => {
						chars.next();
						state = State::Block;
						out.push_str("  ");
					}
					_ => out.push(c),
				},
				'"' => {
					state = State::Text;
					out.push(' ');
				}
				_ => out.push(c),
			},
			State::Line => {
				if c == '\n' {
					state = State::Code;
					out.push('\n');
				} else {
					out.push(' ');
				}
			}
			State::Block => {
				if c == '*' && chars.peek() == Some(&'/') {
					chars.next();
					state = State::Code;
					out.push_str("  ");
				} else {
					out.push(if c == '\n' { '\n' } else { ' ' });
				}
			}
			State::Text => {
				if c == '\\' {
					chars.next();
					out.push_str("  ");
				} else if c == '"' {
					state = State::Code;
					out.push(' ');
				} else {
					out.push(if c == '\n' { '\n' } else { ' ' });
				}
			}
		}
	}
	out
}

/// Test modules vanish from the code the boundaries apply to.
fn production_code(source: &str) -> String {
	let code = rust_code(source);
	let pattern =
		Regex::new(r"#\s*\[\s*cfg\s*\(\s*(?:all\s*\(\s*)?test\b[^\]]*\]\s*mod\s+\w+\s*\{")
			.expect("test module pattern");
	let bytes = code.as_bytes();
	let mut regions = Vec::new();
	for found in pattern.find_iter(&code) {
		let (mut end, mut depth) = (found.end(), 1);
		while end < bytes.len() && depth > 0 {
			depth += i32::from(bytes[end] == b'{') - i32::from(bytes[end] == b'}');
			end += 1;
		}
		regions.push((found.start(), end));
	}
	let mut code = code;
	for (start, end) in regions.iter().rev() {
		code.replace_range(
			*start..*end,
			&code[*start..*end]
				.chars()
				.map(|c| if c == '\n' { '\n' } else { ' ' })
				.collect::<String>(),
		);
	}
	code
}

fn rust_files(directory: &Path) -> Vec<PathBuf> {
	let mut files = Vec::new();
	let mut stack = vec![directory.to_path_buf()];
	while let Some(directory) = stack.pop() {
		let mut entries: Vec<_> = fs::read_dir(&directory)
			.into_iter()
			.flatten()
			.filter_map(|entry| entry.ok())
			.map(|entry| entry.path())
			.collect();
		entries.sort();
		for path in entries {
			if path.is_dir() {
				stack.push(path);
			} else if path.extension().is_some_and(|extension| extension == "rs") {
				files.push(path);
			}
		}
	}
	files.sort();
	files
}

fn dependencies(table: &toml::Table, context: &str, errors: &mut Vec<String>) {
	for (key, value) in table {
		if matches!(
			key.as_str(),
			"dependencies" | "build-dependencies" | "dev-dependencies"
		) {
			let Some(dependencies) = value.as_table() else {
				continue;
			};
			let allowed: &[&str] = if key == "dev-dependencies" {
				&["serde", "serde_json"]
			} else {
				&["serde"]
			};
			for (name, options) in dependencies {
				let package = options
					.as_table()
					.and_then(|options| options.get("package"))
					.and_then(toml::Value::as_str)
					.unwrap_or(name);
				if !allowed.contains(&package) {
					errors.push(format!(
						"neptune-model {context}{key}: forbidden dependency {package}"
					));
				}
			}
		} else if let Some(nested) = value.as_table() {
			dependencies(nested, &format!("{context}{key}."), errors);
		}
	}
}

fn check(root: &Path) -> Vec<String> {
	let mut errors = Vec::new();
	let manifest_path = root.join("crates/neptune-model/Cargo.toml");
	if !manifest_path.is_file() {
		errors.push("Missing pure model manifest".to_string());
		return errors;
	}
	let manifest: toml::Table =
		toml::from_str(&fs::read_to_string(&manifest_path).expect("the pure model manifest reads"))
			.expect("the pure model manifest parses");
	dependencies(&manifest, "", &mut errors);

	let backend = Regex::new(
		r"\b(?:eframe|egui|terminal_core|alacritty_terminal|portable_pty|fs|process|thread)\b",
	)
	.expect("backend pattern");
	for path in rust_files(&root.join("crates/neptune-model/src")) {
		reject(
			root,
			&path,
			&rust_code(&fs::read_to_string(&path).expect("model source reads")),
			&backend,
			"pure model imports a runtime/backend capability",
			&mut errors,
		);
	}

	let internals =
		Regex::new(r"\b(?:alacritty_terminal|portable_pty)\b").expect("internals pattern");
	let live_lock = Regex::new(r"\.\s*lock\s*\(").expect("lock pattern");
	let live_session =
		Regex::new(r"\b(?:TerminalSession|SessionOptions|MutexGuard)\b").expect("session pattern");
	for path in rust_files(&root.join("src")) {
		let code = production_code(&fs::read_to_string(&path).expect("desktop source reads"));
		let relative = path
			.strip_prefix(root)
			.expect("desktop source under the root");
		reject(
			root,
			&path,
			&code,
			&internals,
			"desktop imports terminal backend internals",
			&mut errors,
		);
		if !relative.iter().any(|part| part == "runtime") {
			reject(
				root,
				&path,
				&code,
				&live_lock,
				"UI/persistence must not receive or lock live terminal state",
				&mut errors,
			);
		}
		if relative.iter().any(|part| part == "terminal_view") {
			reject(
				root,
				&path,
				&code,
				&live_session,
				"renderer receives a live session or mutex guard",
				&mut errors,
			);
		}
	}

	let exposed_lock = Regex::new(r"pub\s+fn\s+lock\s*\(").expect("exposed lock pattern");
	for path in rust_files(&root.join("crates/terminal-core/src")) {
		let code = production_code(&fs::read_to_string(&path).expect("backend source reads"));
		reject(
			root,
			&path,
			&code,
			&exposed_lock,
			"terminal-core exposes a mutable backend lock",
			&mut errors,
		);
	}
	errors
}

fn reject(
	root: &Path, path: &Path, code: &str, pattern: &Regex, message: &str, errors: &mut Vec<String>,
) {
	for found in pattern.find_iter(code) {
		let line = code[..found.start()].matches('\n').count() + 1;
		let relative = path.strip_prefix(root).expect("source under the root");
		errors.push(format!("{}:{line}: {message}", relative.display()));
	}
}

pub fn run(self_test: bool) -> ExitCode {
	if self_test {
		let failures = [
			case_utf8_sources_stay_decodable,
			case_target_table_dependency,
		]
		.into_iter()
		.chain([
			case_renderer_fixture_and_rejection,
			case_backend_import_and_lock,
		])
		.filter_map(|case| case().err())
		.collect::<Vec<_>>();
		if failures.is_empty() {
			println!("self-test passed (4)");
			ExitCode::SUCCESS
		} else {
			for failure in failures {
				eprintln!("{failure}");
			}
			ExitCode::FAILURE
		}
	} else {
		let root = Path::new(env!("CARGO_MANIFEST_DIR"))
			.parent()
			.expect("the crate lives in the repository root")
			.to_path_buf();
		let errors = check(&root);
		if errors.is_empty() {
			println!(
				"Architecture boundaries passed: pure model, sealed backend, snapshot-only renderer"
			);
			ExitCode::SUCCESS
		} else {
			for error in errors {
				eprintln!("{error}");
			}
			ExitCode::FAILURE
		}
	}
}

fn scaffold(root: &Path) -> std::io::Result<()> {
	fs::create_dir_all(root.join("crates/neptune-model/src"))?;
	fs::create_dir_all(root.join("src/terminal_view"))?;
	fs::create_dir_all(root.join("crates/terminal-core/src"))?;
	fs::write(
		root.join("crates/neptune-model/Cargo.toml"),
		"[package]\nname=\"neptune-model\"\n[dependencies]\nserde=\"1\"\n",
	)
}

fn case_utf8_sources_stay_decodable() -> Result<(), String> {
	let root = std::env::temp_dir().join(format!("xtask-arch-utf8-{}", std::process::id()));
	fs::create_dir_all(&root).map_err(|error| error.to_string())?;
	scaffold(&root).map_err(|error| error.to_string())?;
	for relative in [
		"crates/neptune-model/Cargo.toml",
		"crates/neptune-model/src/lib.rs",
		"src/app.rs",
		"crates/terminal-core/src/lib.rs",
	] {
		let path = root.join(relative);
		let append = |text: &str| {
			use std::io::Write;
			fs::OpenOptions::new()
				.append(true)
				.create(true)
				.open(&path)
				.and_then(|mut file| file.write_all(text.as_bytes()))
				.map_err(|error| error.to_string())
		};
		if path
			.extension()
			.is_some_and(|extension| extension == "toml")
		{
			append("# \u{0141}\n")?;
		} else {
			append("// \u{0141}\n")?;
		}
	}
	let passed = check(&root).is_empty();
	fs::remove_dir_all(&root).ok();
	if passed {
		Ok(())
	} else {
		Err("non-ASCII source text broke the checker".to_string())
	}
}

fn case_target_table_dependency() -> Result<(), String> {
	let root = std::env::temp_dir().join(format!("xtask-arch-target-{}", std::process::id()));
	fs::create_dir_all(&root).map_err(|error| error.to_string())?;
	scaffold(&root).map_err(|error| error.to_string())?;
	let manifest = root.join("crates/neptune-model/Cargo.toml");
	let mut source = fs::read_to_string(&manifest).map_err(|error| error.to_string())?;
	source.push_str(
		"[target.'cfg(unix)'.dependencies]\nengine={package=\"alacritty_terminal\",version=\"1\"}\n",
	);
	fs::write(&manifest, source).map_err(|error| error.to_string())?;
	let reported = check(&root)
		.iter()
		.any(|error| error.contains("forbidden dependency alacritty_terminal"));
	fs::remove_dir_all(&root).ok();
	reported
		.then_some(())
		.ok_or_else(|| "a dependency hidden in a target table went unreported".to_string())
}

fn case_renderer_fixture_and_rejection() -> Result<(), String> {
	let root = std::env::temp_dir().join(format!("xtask-arch-renderer-{}", std::process::id()));
	fs::create_dir_all(&root).map_err(|error| error.to_string())?;
	scaffold(&root).map_err(|error| error.to_string())?;
	let path = root.join("src/terminal_view/paint.rs");
	fs::write(
		&path,
		"// TerminalSession\n#[cfg(test)]\nmod tests { use terminal_core::TerminalSession; }\n",
	)
	.map_err(|error| error.to_string())?;
	let fixture_ignored = check(&root).is_empty();
	fs::write(
		&path,
		"fn paint(session: &terminal_core::TerminalSession) {}\n",
	)
	.map_err(|error| error.to_string())?;
	let rejection = check(&root)
		.iter()
		.any(|error| error.contains("renderer receives"));
	fs::remove_dir_all(&root).ok();
	if fixture_ignored && rejection {
		Ok(())
	} else {
		Err("the renderer boundary did not tell a fixture from a live session".to_string())
	}
}

fn case_backend_import_and_lock() -> Result<(), String> {
	let root = std::env::temp_dir().join(format!("xtask-arch-backend-{}", std::process::id()));
	fs::create_dir_all(&root).map_err(|error| error.to_string())?;
	scaffold(&root).map_err(|error| error.to_string())?;
	fs::write(
		root.join("src/app.rs"),
		"use terminal_core::alacritty_terminal;\nfn draw() { session.lock(); }\n",
	)
	.map_err(|error| error.to_string())?;
	let errors = check(&root);
	let backend = errors
		.iter()
		.any(|error| error.contains("backend internals"));
	let lock = errors
		.iter()
		.any(|error| error.contains("live terminal state"));
	fs::remove_dir_all(&root).ok();
	if backend && lock {
		Ok(())
	} else {
		Err("the desktop boundary missed a backend import or a terminal lock".to_string())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn utf8_sources_stay_decodable() {
		case_utf8_sources_stay_decodable().unwrap();
	}

	#[test]
	fn a_backend_dependency_hidden_in_a_target_table_is_rejected() {
		case_target_table_dependency().unwrap();
	}

	#[test]
	fn a_renderer_fixture_is_ignored_and_a_live_session_is_rejected() {
		case_renderer_fixture_and_rejection().unwrap();
	}

	#[test]
	fn a_desktop_backend_import_and_terminal_lock_are_rejected() {
		case_backend_import_and_lock().unwrap();
	}
}
