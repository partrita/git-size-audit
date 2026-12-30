use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(git_size_audit::cli::main(
        &std::env::args().skip(1).collect::<Vec<_>>(),
    ))
}
