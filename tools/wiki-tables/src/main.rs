//! Writes the tables on the wiki whose facts are defined in the shared crates.
//! The pages include the files with `![[generated/<name>.md]]`.

mod bootloader;
mod faults;
mod messages;
mod table;

use std::path::PathBuf;
use std::process::ExitCode;
use std::{env, fs, io};

fn main() -> ExitCode {
    let Some(dir) = env::args_os().nth(1).map(PathBuf::from) else {
        eprintln!("usage: wiki-tables <output directory>");
        return ExitCode::FAILURE;
    };

    match write(&dir) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("wiki-tables: {}: {error}", dir.display());
            ExitCode::FAILURE
        }
    }
}

fn write(dir: &PathBuf) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for (name, table) in [
        ("faults-main", faults::faults(false).to_string()),
        ("faults-supervisor", faults::faults(true).to_string()),
        ("aphid-can-messages", messages::overview().to_string()),
        ("aphid-can-layouts", messages::layouts()),
        ("bms-block-reasons", messages::block_reasons().to_string()),
        ("bms-open-reasons", messages::open_reasons().to_string()),
        ("bms-trip-reasons", messages::trip_reasons().to_string()),
        ("bootloader-frames", bootloader::frames().to_string()),
        ("bootloader-errors", bootloader::errors().to_string()),
        (
            "bootloader-image-status",
            bootloader::image_status().to_string(),
        ),
        ("bootloader-ecu-types", bootloader::ecu_types().to_string()),
        ("bootloader-node-ids", bootloader::node_ids().to_string()),
    ] {
        fs::write(dir.join(name).with_extension("md"), table)?;
    }
    Ok(())
}
