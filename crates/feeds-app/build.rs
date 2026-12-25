//! Embeds the application icon into the Windows executable.

use std::process::ExitCode;

fn main() -> ExitCode {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return ExitCode::SUCCESS;
    }

    println!("cargo:rerun-if-changed=feeds.rc");
    println!("cargo:rerun-if-changed=icons/icon.ico");
    match embed_resource::compile("feeds.rc", embed_resource::NONE).manifest_optional() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            println!("cargo::error=could not embed the Windows icon resource: {error}");
            ExitCode::FAILURE
        }
    }
}
