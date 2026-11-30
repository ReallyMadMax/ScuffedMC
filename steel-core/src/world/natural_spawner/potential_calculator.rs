//! Vanilla `PotentialCalculator`: point charges that keep costly mobs from crowding.

use steel_utils::BlockPos;

/// A charged mob position.
struct PointCharge {
    pos: BlockPos,
    charge: f64,
}

impl PointCharge {
    /// The charge over the distance to `pos`, infinite at the charge itself.
    fn get_potential_change(&self, pos: BlockPos) -> f64 {
        let dx = f64::from(self.pos.x()) - f64::from(pos.x());
        let dy = f64::from(self.pos.y()) - f64::from(pos.y());
        let dz = f64::from(self.pos.z()) - f64::from(pos.z());
        let dist_sqr = dx * dx + dy * dy + dz * dz;
        if dist_sqr == 0.0 {
            f64::INFINITY
        } else {
            self.charge / dist_sqr.sqrt()
        }
    }
}

/// The spawn potential of the mobs counted this tick.
#[derive(Default)]
pub(crate) struct PotentialCalculator {
    charges: Vec<PointCharge>,
}

impl PotentialCalculator {
    /// Removes every charge, keeping the allocation for the next tick.
    pub(crate) fn clear(&mut self) {
        self.charges.clear();
    }

    /// Adds a mob's charge; a zero charge adds nothing.
    pub(crate) fn add_charge(&mut self, pos: BlockPos, charge: f64) {
        if charge != 0.0 {
            self.charges.push(PointCharge { pos, charge });
        }
    }

    /// The energy a new mob of `charge` at `pos` would add to the field.
    pub(crate) fn get_potential_energy_change(&self, pos: BlockPos, charge: f64) -> f64 {
        if charge == 0.0 {
            return 0.0;
        }
        let potential_change = self
            .charges
            .iter()
            .fold(0.0, |sum, point| sum + point.get_potential_change(pos));
        potential_change * charge
    }
}

#[cfg(test)]
mod tests {
    use steel_utils::BlockPos;

    use super::PotentialCalculator;

    #[test]
    fn energy_change_sums_charge_over_distance_times_new_charge() {
        let mut potential = PotentialCalculator::default();
        potential.add_charge(BlockPos::new(0, 64, 0), 0.7);
        potential.add_charge(BlockPos::new(0, 64, 0), 0.0);
        potential.add_charge(BlockPos::new(3, 68, 0), 1.0);

        // 0.7 / 10 from the first charge, 1.0 / 5 from the second, scaled by 0.5.
        let change = potential.get_potential_energy_change(BlockPos::new(3, 64, 10), 0.5);
        let expected = f64::midpoint(0.7 / f64::sqrt(109.0), 1.0 / f64::sqrt(116.0));
        assert!(
            (change - expected).abs() < 1.0e-12,
            "{change} != {expected}"
        );
    }

    #[test]
    fn a_charge_at_the_same_block_is_infinite_and_zero_charge_costs_nothing() {
        let mut potential = PotentialCalculator::default();
        potential.add_charge(BlockPos::new(1, 2, 3), 0.15);

        assert_eq!(
            potential.get_potential_energy_change(BlockPos::new(1, 2, 3), 1.0),
            f64::INFINITY
        );
        assert_eq!(
            potential.get_potential_energy_change(BlockPos::new(1, 2, 3), 0.0),
            0.0
        );
    }
}
