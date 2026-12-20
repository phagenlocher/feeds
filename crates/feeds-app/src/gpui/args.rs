//! Command-line arguments for the GPUI application.

use std::path::PathBuf;

use clap::Parser;

/// Command-line arguments.
#[derive(Debug, Parser)]
#[command(name = "feeds", version = feeds_core::APP_VERSION, about = "RSS/Atom indexer")]
pub(super) struct Args {
    /// Data directory for feeds.db (default: ~/.feeds)
    #[arg(short = 'd', long = "data-dir")]
    pub data_dir: Option<PathBuf>,
    /// Enable debug logging
    #[arg(short = 'v', long = "verbose")]
    pub verbose: bool,
}
