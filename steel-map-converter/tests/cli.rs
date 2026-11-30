//! The command's exit status and report, run as a player would run it.

use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs};

use flate2::Compression;
use flate2::write::GzEncoder;
use simdnbt::owned::{BaseNbt, Nbt};
use steel_utils::nbt::parse_snbt_compound;

struct Worlds(PathBuf);

impl Worlds {
    fn new(name: &str) -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time should be after the Unix epoch")
            .as_nanos();
        let root = env::temp_dir().join(format!("steel-map-converter-cli-{name}-{unique}"));
        fs::create_dir_all(root.join("vanilla/data/minecraft/maps")).expect("vanilla dirs");
        fs::create_dir_all(root.join("steel")).expect("steel dir");
        fs::write(root.join("steel/level.toml"), "seed = 0\n").expect("level.toml");
        Self(root)
    }

    fn write_map(&self, id: i32, snbt: &str) {
        let root = parse_snbt_compound(snbt).expect("test SNBT parses");
        let mut plain = Vec::new();
        Nbt::Some(BaseNbt::new("", root)).write(&mut plain);
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&plain).expect("gzip in memory");
        fs::write(
            self.0.join(format!("vanilla/data/minecraft/maps/{id}.dat")),
            encoder.finish().expect("gzip in memory"),
        )
        .expect("map file");
    }

    fn run(&self, extra: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_steel-map-converter"))
            .arg(self.0.join("vanilla"))
            .arg(self.0.join("steel"))
            .args(extra)
            .output()
            .expect("the converter runs")
    }
}

impl Drop for Worlds {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const GOOD_MAP: &str =
    r#"{DataVersion:5023,data:{dimension:"minecraft:overworld",xCenter:0,zCenter:0,colors:[B;]}}"#;

#[test]
fn a_clean_import_succeeds_and_prints_the_counter() {
    let worlds = Worlds::new("clean");
    worlds.write_map(3, GOOD_MAP);
    let output = worlds.run(&[]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(stdout.contains("Imported 1 map: 3"), "{stdout}");
    assert!(
        stdout.contains("Steel last_id is now 3 (was -1)"),
        "{stdout}"
    );
    assert!(worlds.0.join("steel/data/maps/3.bin").exists());
}

#[test]
fn a_failed_map_fails_the_command() {
    let worlds = Worlds::new("failed");
    worlds.write_map(0, GOOD_MAP);
    worlds.write_map(1, "{DataVersion:9999,data:{}}");
    let output = worlds.run(&["--dry-run"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success(), "{stdout}");
    assert!(stdout.contains("Would import 1 map: 0"), "{stdout}");
    assert!(
        stdout.contains("map 1: saved with data version 9999"),
        "{stdout}"
    );
    assert!(!worlds.0.join("steel/data").exists());
}

#[test]
fn bad_arguments_fail_before_any_write() {
    let worlds = Worlds::new("arguments");
    worlds.write_map(0, GOOD_MAP);
    let output = worlds.run(&["--remap-dimension", "overworld"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("VANILLA=STEEL"));
    fs::remove_file(worlds.0.join("steel/level.toml")).expect("remove level.toml");
    let output = worlds.run(&[]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("not a Steel world folder"));
    assert!(!worlds.0.join("steel/data").exists());
}
