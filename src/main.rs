use std::{
    process::ExitCode,
    sync::{atomic::AtomicBool, Arc},
};

use env_logger::Env;
use signal_hook::{consts::SIGTERM, flag};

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

    let shutdown = Arc::new(AtomicBool::new(false));
    let _sigterm_handler = flag::register(SIGTERM, Arc::clone(&shutdown))?;
    daemon::socket::serve(&config, &shutdown)?;

    log::info!("Daemon stopped");
    Ok(())
}
