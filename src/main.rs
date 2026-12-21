//! Native command-line entry point.

fn main() -> std::process::ExitCode {
    std::process::ExitCode::from(inference_engine::cli::run(
        std::env::args_os().skip(1).collect(),
    ))
}
