use std::io::{Result, Write};

use steel_macros::ClientPacket;
use steel_registry::packets::play::C_BOSS_EVENT;
use steel_utils::{codec::VarInt, serial::WriteTo};
use text_components::TextComponent;
use uuid::Uuid;

/// Vanilla `BossEvent.BossBarColor`, in its network order.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BossBarColor {
    Pink = 0,
    Blue = 1,
    Red = 2,
    Green = 3,
    Yellow = 4,
    Purple = 5,
    White = 6,
}

/// Vanilla `BossEvent.BossBarOverlay`, in its network order.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BossBarOverlay {
    Progress = 0,
    Notched6 = 1,
    Notched10 = 2,
    Notched12 = 3,
    Notched20 = 4,
}

/// Vanilla `ClientboundBossEventPacket.encodeProperties` flags.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BossBarProperties {
    pub darken_screen: bool,
    pub play_music: bool,
    pub create_world_fog: bool,
}

impl BossBarProperties {
    const FLAG_DARKEN: u8 = 1;
    const FLAG_MUSIC: u8 = 2;
    const FLAG_FOG: u8 = 4;

    const fn encode(self) -> u8 {
        let mut flags = 0;
        if self.darken_screen {
            flags |= Self::FLAG_DARKEN;
        }
        if self.play_music {
            flags |= Self::FLAG_MUSIC;
        }
        if self.create_world_fog {
            flags |= Self::FLAG_FOG;
        }
        flags
    }
}

/// One `ClientboundBossEventPacket` operation.
#[derive(Clone, Debug)]
pub enum BossEventOperation {
    Add {
        name: TextComponent,
        progress: f32,
        color: BossBarColor,
        overlay: BossBarOverlay,
        properties: BossBarProperties,
    },
    Remove,
    UpdateProgress(f32),
    UpdateName(TextComponent),
    UpdateStyle {
        color: BossBarColor,
        overlay: BossBarOverlay,
    },
    UpdateProperties(BossBarProperties),
}

impl BossEventOperation {
    const fn type_id(&self) -> i32 {
        match self {
            Self::Add { .. } => 0,
            Self::Remove => 1,
            Self::UpdateProgress(_) => 2,
            Self::UpdateName(_) => 3,
            Self::UpdateStyle { .. } => 4,
            Self::UpdateProperties(_) => 5,
        }
    }
}

/// Vanilla `ClientboundBossEventPacket`: adds, changes or removes a boss bar.
#[derive(ClientPacket, Clone, Debug)]
#[packet_id(Play = C_BOSS_EVENT)]
pub struct CBossEvent {
    pub id: Uuid,
    pub operation: BossEventOperation,
}

impl WriteTo for CBossEvent {
    fn write(&self, writer: &mut impl Write) -> Result<()> {
        self.id.write(writer)?;
        VarInt(self.operation.type_id()).write(writer)?;
        match &self.operation {
            BossEventOperation::Add {
                name,
                progress,
                color,
                overlay,
                properties,
            } => {
                name.write(writer)?;
                progress.write(writer)?;
                VarInt(*color as i32).write(writer)?;
                VarInt(*overlay as i32).write(writer)?;
                properties.encode().write(writer)?;
            }
            BossEventOperation::Remove => {}
            BossEventOperation::UpdateProgress(progress) => progress.write(writer)?,
            BossEventOperation::UpdateName(name) => name.write(writer)?,
            BossEventOperation::UpdateStyle { color, overlay } => {
                VarInt(*color as i32).write(writer)?;
                VarInt(*overlay as i32).write(writer)?;
            }
            BossEventOperation::UpdateProperties(properties) => {
                properties.encode().write(writer)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: Uuid = Uuid::from_u128(0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10);

    fn encode(operation: BossEventOperation) -> Vec<u8> {
        let mut buf = Vec::new();
        CBossEvent { id: ID, operation }.write(&mut buf).unwrap();
        buf
    }

    #[test]
    fn remove_is_the_id_and_operation_one() {
        let mut expected = ID.as_bytes().to_vec();
        expected.push(1);
        assert_eq!(encode(BossEventOperation::Remove), expected);
    }

    #[test]
    fn style_writes_color_then_overlay() {
        let buf = encode(BossEventOperation::UpdateStyle {
            color: BossBarColor::Red,
            overlay: BossBarOverlay::Notched10,
        });
        assert_eq!(&buf[16..], &[4, 2, 2]);
    }

    #[test]
    fn properties_pack_darken_music_and_fog_flags() {
        let buf = encode(BossEventOperation::UpdateProperties(BossBarProperties {
            darken_screen: true,
            play_music: false,
            create_world_fog: true,
        }));
        assert_eq!(&buf[16..], &[5, 0b101]);
    }

    #[test]
    fn progress_is_a_big_endian_float() {
        let buf = encode(BossEventOperation::UpdateProgress(0.5));
        let mut expected = vec![2];
        expected.extend_from_slice(&0.5_f32.to_be_bytes());
        assert_eq!(&buf[16..], expected.as_slice());
    }
}
