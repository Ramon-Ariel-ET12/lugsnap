use tracing_subscriber::EnvFilter;

/// Initializes stderr tracing according to verbosity flags and `RUST_LOG`.
///
/// Logging never goes to stdout, so JSON and plain-text command output remain
/// machine-readable.
pub fn init(verbose: u8, quiet: bool) {
    let default_level = if quiet {
        "error"
    } else if verbose >= 2 {
        "trace"
    } else if verbose == 1 {
        "debug"
    } else {
        "warn"
    };

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(format!("lugsnap={default_level},warn")));

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .without_time()
        .try_init();
}
