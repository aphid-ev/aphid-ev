//! Puts the firmware of the ECUs inside the manager.
//!
//! `MANAGER_FIRMWARE` has the names of the firmwares, separated by spaces. Each
//! one has to be built and sealed already, which `just manager package` does.
//! Without the variable the manager has no firmware inside.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs};

use boot_image::Expected;
use boot_protocol::EcuType;

const VARIABLE: &str = "MANAGER_FIRMWARE";

/// A firmware of this repository that runs behind the bootloader.
struct Firmware {
    /// The name of its package, and of its image.
    name: &'static str,
    /// Its workspace, from the root of the repository.
    workspace: &'static str,
    target: &'static str,
    ecu: EcuType,
}

const FIRMWARES: [Firmware; 3] = [
    Firmware {
        name: "vcm-main",
        workspace: "ecus/vcm/firmware/main",
        target: "thumbv7em-none-eabihf",
        ecu: EcuType::VcmMain,
    },
    Firmware {
        name: "vcm-supervisor",
        workspace: "ecus/vcm/firmware/supervisor",
        target: "thumbv7em-none-eabihf",
        ecu: EcuType::VcmSupervisor,
    },
    Firmware {
        name: "bms",
        workspace: "ecus/bms/firmware",
        target: "thumbv7em-none-eabihf",
        ecu: EcuType::Bms,
    },
];

impl Firmware {
    fn find(name: &str) -> Result<&'static Self, String> {
        FIRMWARES
            .iter()
            .find(|firmware| firmware.name == name)
            .ok_or_else(|| format!("{VARIABLE} has the unknown firmware {name:?}"))
    }

    /// The path of the image, once it is the one that its `Cargo.toml` describes.
    fn checked_image(&self, repository: &Path) -> Result<PathBuf, String> {
        let workspace = repository.join(self.workspace);
        let manifest = workspace.join("Cargo.toml");
        let image = workspace.join(format!("target/{}/release/{}.bin", self.target, self.name));
        for path in [&manifest, &image] {
            println!("cargo::rerun-if-changed={}", path.display());
        }

        let text = fs::read_to_string(&manifest)
            .map_err(|error| format!("{}: {error}", manifest.display()))?;
        let version = text
            .lines()
            .find_map(|line| line.strip_prefix("version = \"")?.strip_suffix('"'))
            .ok_or_else(|| format!("{}: no version", manifest.display()))?;
        let bytes = fs::read(&image).map_err(|error| format!("{}: {error}", image.display()))?;
        let expected = Expected {
            ecu: self.ecu,
            version,
        };
        expected
            .check(&bytes)
            .map_err(|error| format!("{}: {error}", image.display()))?;

        Ok(image)
    }
}

/// The source of a slice with the bytes of every image.
fn embed(names: &str) -> Result<String, String> {
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let images = names
        .split_whitespace()
        .map(|name| {
            let image = Firmware::find(name)?.checked_image(&repository)?;
            Ok(format!(
                "include_bytes!({:?}),",
                image.display().to_string()
            ))
        })
        .collect::<Result<String, String>>()?;
    Ok(format!("&[{images}]"))
}

fn main() -> ExitCode {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed={VARIABLE}");

    let written = embed(&env::var(VARIABLE).unwrap_or_default()).and_then(|source| {
        let directory = env::var("OUT_DIR").map_err(|error| error.to_string())?;
        fs::write(Path::new(&directory).join("firmware.rs"), source)
            .map_err(|error| error.to_string())
    });
    match written {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            println!("cargo::error={error}");
            ExitCode::FAILURE
        }
    }
}
