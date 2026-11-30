//! Command-line entry point of the vanilla map converter.

use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Arg, ArgAction, ArgMatches, Command, value_parser};
use steel_map_converter::{ConvertOptions, DimensionRemap, convert};
use tokio::runtime::Builder;

/// Exit code when a map failed to import or the run could not start.
const EXIT_FAILED: u8 = 1;

const ABOUT: &str = "Imports the maps of a vanilla Minecraft world into a Steel domain.";
const LONG_ABOUT: &str = "Imports the maps of a vanilla Minecraft world into a Steel domain.

Stop the Steel server before running this. Steel keeps no lock file on its worlds, so this \
tool cannot tell whether the server is running. A running server keeps its own copy of the \
map id counter and of which maps exist, so it would hand out imported ids again and \
overwrite the imported maps.

Maps keep their vanilla ids, because map items refer to them. A map id Steel already has is \
skipped and listed, never overwritten. Steel's id counter is raised past every vanilla map id \
found. The command exits unsuccessfully if any map failed to import.";

fn command() -> Command {
    Command::new("steel-map-converter")
        .about(ABOUT)
        .long_about(LONG_ABOUT)
        .arg(
            Arg::new("vanilla-world")
                .value_name("VANILLA_WORLD")
                .help("Vanilla world folder, the one holding level.dat")
                .required(true)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("steel-world")
                .value_name("STEEL_WORLD")
                .help(
                    "Folder of the Steel domain's default world, such as \
                     saves/minecraft/worlds/overworld",
                )
                .required(true)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("dry-run")
                .long("dry-run")
                .help("Report what would be imported without writing anything")
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("remap-dimension")
                .long("remap-dimension")
                .value_name("VANILLA=STEEL")
                .help(
                    "Store maps of a vanilla dimension under another Steel world key, such as \
                     minecraft:overworld=survival:overworld; repeat for each dimension",
                )
                .action(ArgAction::Append),
        )
}

fn options(matches: &ArgMatches) -> Result<ConvertOptions, String> {
    let path = |name: &str| {
        matches
            .get_one::<PathBuf>(name)
            .cloned()
            .ok_or_else(|| format!("missing {name}"))
    };
    let remaps = matches
        .get_many::<String>("remap-dimension")
        .into_iter()
        .flatten()
        .map(String::as_str);
    Ok(ConvertOptions {
        vanilla_world: path("vanilla-world")?,
        steel_world: path("steel-world")?,
        dry_run: matches.get_flag("dry-run"),
        dimension_remap: DimensionRemap::parse(remaps)?,
    })
}

fn main() -> ExitCode {
    let options = match options(&command().get_matches()) {
        Ok(options) => options,
        Err(error) => return fail(&error),
    };
    let runtime = match Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => return fail(&format!("could not start the I/O runtime: {error}")),
    };
    match runtime.block_on(convert(&options)) {
        Ok(report) => {
            let _ = writeln!(io::stdout().lock(), "{report}");
            if report.has_failures() {
                ExitCode::from(EXIT_FAILED)
            } else {
                ExitCode::SUCCESS
            }
        }
        Err(error) => fail(&error.to_string()),
    }
}

fn fail(message: &str) -> ExitCode {
    let _ = writeln!(io::stderr().lock(), "error: {message}");
    ExitCode::from(EXIT_FAILED)
}
