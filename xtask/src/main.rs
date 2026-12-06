//! Repository automation invoked as `cargo run -p xtask -- <task>`.

mod architecture;

fn main() -> std::process::ExitCode {
	let task = std::env::args().nth(1);
	match task.as_deref() {
		Some("architecture") => {
			architecture::run(std::env::args().nth(2).as_deref() == Some("--self-test"))
		}
		_ => {
			eprintln!("usage: cargo run -p xtask -- architecture [--self-test]");
			std::process::ExitCode::from(2)
		}
	}
}
