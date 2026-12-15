//! Optional Ancestry character records, shared across domains.
pub(crate) mod builds;
pub(crate) mod powers;
use crate::{player::Player, server::Server};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::PathBuf};
use steel_protocol::packets::common::CCustomPayload;
use steel_utils::{Identifier, locks::SyncMutex};
use uuid::Uuid;

/// The v1 client reads a single UTF-8 string (CCustomPayload adds its length).
pub const CHANNEL: Identifier = Identifier::new_static("steel", "heritage_v1");

/// Configuration messages and play-phase nameplate updates share this channel.
#[must_use]
pub fn message(text: &str) -> CCustomPayload {
    CCustomPayload::new(CHANNEL, Box::from(text.as_bytes()))
}

/// Stable identifiers are stored by name, independent of their display order.
#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Character {
    ancestry: Ancestry,
    class: Class,
}

#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
enum Ancestry {
    Human,
    Dwarf,
    Elf,
    Orc,
    Halfling,
    Tiefling,
}

#[derive(Debug, Copy, Clone, Serialize, Deserialize, PartialEq, Eq)]
enum Class {
    Fighter,
    Mage,
    Archer,
    Assassin,
    Cleric,
    Paladin,
    Druid,
    Bard,
}

impl Character {
    /// Parse exactly one ancestry and class. Identity always comes from the connection.
    #[must_use]
    pub fn parse(data: &[u8]) -> Option<Self> {
        let (ancestry, class) = std::str::from_utf8(data).ok()?.split_once(' ')?;
        type Name<'a> = serde::de::value::StrDeserializer<'a, serde::de::value::Error>;
        Some(Self {
            ancestry: Ancestry::deserialize(Name::new(ancestry)).ok()?,
            class: Class::deserialize(Name::new(class)).ok()?,
        })
    }

    fn label(self, id: Uuid) -> CCustomPayload {
        message(&format!("{id} {:?} {:?}", self.ancestry, self.class))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Station {
    domain: String,
    world: String,
    position: [f64; 3],
}

#[derive(Clone, Serialize, Deserialize)]
struct Record {
    #[serde(flatten)]
    character: Character,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    stations: Vec<[Station; 2]>,
}

/// Serialize selection and admin resets, publishing changes only after an atomic rename.
pub struct Heritage {
    pub(crate) powers: powers::PowerBook,
    path: PathBuf,
    records: SyncMutex<BTreeMap<Uuid, Record>>,
}

impl Heritage {
    pub(crate) fn configured() -> io::Result<Option<Self>> {
        std::env::var_os("STEEL_HERITAGE_FILE")
            .map(|path| Self::open(path.into()))
            .transpose()
    }

    fn open(path: PathBuf) -> io::Result<Self> {
        let records = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(error),
        };
        Ok(Self {
            path,
            records: SyncMutex::new(records),
            powers: powers::PowerBook::default(),
        })
    }

    /// Look up the current choice by authenticated profile.
    #[must_use]
    pub fn get(&self, id: Uuid) -> Option<Character> {
        self.records.lock().get(&id).map(|record| record.character)
    }

    /// Returns false when the record was already selected.
    pub fn select(&self, id: Uuid, choice: Character) -> io::Result<bool> {
        self.change(id, Some(choice))
    }

    pub(crate) fn reset(&self, id: Uuid) -> io::Result<bool> {
        let changed = self.change(id, None)?;
        if changed {
            self.powers.reset(id);
        }
        Ok(changed)
    }

    fn change(&self, id: Uuid, choice: Option<Character>) -> io::Result<bool> {
        let mut records = self.records.lock();
        if records.contains_key(&id) == choice.is_some() {
            return Ok(false);
        }
        let mut updated = records.clone();
        if let Some(choice) = choice {
            updated.insert(
                id,
                Record {
                    character: choice,
                    stations: Vec::new(),
                },
            );
        } else {
            updated.remove(&id);
        }
        self.persist(&updated)?;
        *records = updated;
        Ok(true)
    }

    fn add_station(&self, id: Uuid, pair: [Station; 2]) -> io::Result<Option<usize>> {
        let mut records = self.records.lock();
        let mut updated = records.clone();
        let Some(record) = updated.get_mut(&id) else {
            return Ok(None);
        };
        if record.stations.len() >= 5 || record.stations.iter().flatten().any(|s| pair.contains(s))
        {
            return Ok(None);
        }
        record.stations.push(pair);
        let count = record.stations.len();
        self.persist(&updated)?;
        *records = updated;
        Ok(Some(count))
    }

    fn persist(&self, updated: &BTreeMap<Uuid, Record>) -> io::Result<()> {
        let temp = self.path.with_added_extension("tmp");
        fs::write(&temp, serde_json::to_vec_pretty(updated)?)?;
        fs::rename(temp, &self.path)
    }
}

impl Server {
    pub(crate) fn sync_heritage(&self, joining: &Player) {
        let Some(store) = &self.heritage else { return };
        for player in self.get_players() {
            let id = player.gameprofile.id();
            if let Some(character) = store.get(id) {
                if id == joining.gameprofile.id() {
                    self.broadcast_to_online(character.label(id));
                    joining.send_packet(message(&Heritage::available(character.class)));
                    store.powers.sync_timers(joining, self.current_tick());
                } else {
                    joining.send_packet(character.label(id));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_message_matches_fabric_utf_codec() -> io::Result<()> {
        use steel_utils::serial::WriteTo as _;
        let mut encoded = Vec::new();
        message("choose").write(&mut encoded)?;
        assert_eq!(encoded, b"\x11steel:heritage_v1\x06choose");
        Ok(())
    }

    #[test]
    fn failed_write_keeps_selection_open() -> io::Result<()> {
        let id = Uuid::new_v4();
        let path = std::env::temp_dir()
            .join(id.to_string())
            .join("missing.json");
        let store = Heritage::open(path)?;
        let choice = Character::parse(b"Dwarf Fighter").expect("valid Dwarf Fighter");
        assert!(store.select(id, choice).is_err());
        assert_eq!(store.get(id), None);
        Ok(())
    }

    #[test]
    fn selection_survives_restarts_and_requires_reset() -> io::Result<()> {
        let id = Uuid::new_v4();
        let path = std::env::temp_dir().join(format!("heritage-{id}.json"));
        let store = Heritage::open(path.clone())?;
        assert!(Character::parse(b"Elf Archer extra").is_none());
        assert!(Character::parse(b"Unknown Mage").is_none());
        let elf = Character::parse(b"Elf Archer").expect("valid Elf Archer");
        let orc = Character::parse(b"Orc Mage").expect("valid Orc Mage");
        assert!(store.select(id, elf)?);
        let reopened = Heritage::open(path.clone())?;
        assert!(!reopened.select(id, orc)?);
        assert_eq!(reopened.get(id), Some(elf));
        let station = |x| Station {
            domain: "test".into(),
            world: "test:rail".into(),
            position: [x, 90., 1.],
        };
        for i in 0..5 {
            let x = i as f64 * 10.;
            assert_eq!(
                reopened.add_station(id, [station(x), station(x + 5.)])?,
                Some(i + 1)
            );
        }
        let reopened = Heritage::open(path.clone())?;
        assert_eq!(
            reopened.add_station(id, [station(60.), station(65.)])?,
            None
        );
        assert_eq!(reopened.records.lock()[&id].stations[4][1], station(45.));
        assert!(reopened.reset(id)?);
        assert!(Heritage::open(path.clone())?.select(id, orc)?);
        fs::remove_file(path)
    }
}
