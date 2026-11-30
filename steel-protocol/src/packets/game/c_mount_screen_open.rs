use steel_macros::{ClientPacket, WriteTo};
use steel_registry::packets::play::C_MOUNT_SCREEN_OPEN;

/// Opens a mount's inventory screen (vanilla `ClientboundMountScreenOpenPacket`), which
/// has no menu type: the client builds the screen from the mount's entity.
#[derive(ClientPacket, WriteTo, Clone, Debug)]
#[packet_id(Play = C_MOUNT_SCREEN_OPEN)]
pub struct CMountScreenOpen {
    #[write(as = VarInt)]
    pub container_id: i32,
    /// Columns of the mount's chest inventory, zero without one.
    #[write(as = VarInt)]
    pub inventory_columns: i32,
    pub entity_id: i32,
}

#[cfg(test)]
mod tests {
    use steel_utils::{codec::VarInt, serial::WriteTo};

    use super::CMountScreenOpen;

    #[test]
    fn writes_container_id_and_columns_as_var_ints_and_the_entity_id_as_an_int() {
        let packet = CMountScreenOpen {
            container_id: 3,
            inventory_columns: 300,
            entity_id: 0x0102_0304,
        };

        let mut encoded = Vec::new();
        let Ok(()) = packet.write(&mut encoded) else {
            panic!("mount screen packet should encode");
        };

        let mut expected = Vec::new();
        let Ok(()) = VarInt(3).write(&mut expected) else {
            panic!("container id should encode");
        };
        let Ok(()) = VarInt(300).write(&mut expected) else {
            panic!("columns should encode");
        };
        expected.extend_from_slice(&0x0102_0304_i32.to_be_bytes());
        assert_eq!(encoded, expected);
    }
}
