use std::process::ExitCode;

use env_logger::Env;

pub mod daemon;

fn main() -> ExitCode {
    initialize_logging();

    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::error!("Daemon failed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn initialize_logging() {
    env_logger::Builder::from_env(Env::default().default_filter_or("info")).init();
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    log::info!("Telemetry daemon starting");

    let config = daemon::config::Config::default();
    log::info!(
        "Configuration loaded (socket={})",
        config.socket_path.display()
    );

    // TODO: Load runtime overrides and validate daemon configuration.
    // TODO: Bind the Unix socket and apply its configured permissions.
    // TODO: Serve client requests until graceful shutdown is requested.

    log::warn!("Daemon workflow is not implemented yet");
    Ok(())
}
