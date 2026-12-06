//! Repository automation invoked as `cargo run -p xtask -- <task>`.

fn main() -> std::process::ExitCode {
	let args: Vec<String> = std::env::args().skip(1).collect();
	match args.first().map(String::as_str) {
		Some("architecture") => {
			xtask::architecture::run(args.get(1).map(String::as_str) == Some("--self-test"))
		}
		Some("release") => xtask::release::cli(&args[1..]),
		Some("release-notes") => xtask::release_notes::cli(&args[1..]),
		Some("package-linux") => xtask::package::cli(&args[1..]),
		Some("package-macos") => xtask::package_macos::cli(&args[1..]),
		_ => {
			eprintln!("usage: cargo run -p xtask -- architecture [--self-test]");
			eprintln!("       cargo run -p xtask -- release <prepare|validate|manifest|stage> …");
			std::process::ExitCode::from(2)
		}
	}
}
