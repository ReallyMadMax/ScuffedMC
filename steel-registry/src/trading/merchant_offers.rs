//! Vanilla `MerchantOffers`: a merchant's offers in display order.

use std::io::{self, Write};
use std::ops::{Deref, DerefMut};

use crate::item_stack::ItemStack;
use simdnbt::borrow::NbtCompound as BorrowedNbtCompound;
use simdnbt::owned::{NbtCompound, NbtList};
use steel_utils::codec::VarInt;
use steel_utils::serial::WriteTo;

use super::MerchantOffer;

/// Vanilla `MerchantOffers.CODEC`'s list field.
const RECIPES_TAG: &str = "Recipes";

/// A merchant's offers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MerchantOffers(Vec<MerchantOffer>);

impl MerchantOffers {
    /// No offers.
    #[must_use]
    pub const fn new() -> Self {
        Self(Vec::new())
    }

    /// Vanilla `getRecipeFor`: the hinted offer if it is paid for, otherwise the first
    /// offer the payments satisfy.
    #[must_use]
    pub fn get_recipe_for(
        &self,
        buy_a: &ItemStack,
        buy_b: &ItemStack,
        selection_hint: i32,
    ) -> Option<usize> {
        if let Ok(hint) = usize::try_from(selection_hint)
            && hint > 0
            && hint < self.len()
        {
            return self[hint].satisfied_by(buy_a, buy_b).then_some(hint);
        }
        self.iter()
            .position(|offer| offer.satisfied_by(buy_a, buy_b))
    }

    /// Vanilla `MerchantOffers.CODEC` encoding.
    #[must_use]
    pub fn to_nbt(&self) -> NbtCompound {
        let mut nbt = NbtCompound::new();
        let recipes = self.iter().map(MerchantOffer::to_nbt).collect::<Vec<_>>();
        nbt.insert(RECIPES_TAG, NbtList::Compound(recipes));
        nbt
    }

    /// Vanilla `MerchantOffers.CODEC` decoding. Vanilla rejects the whole list when one
    /// offer fails to decode, so this does too.
    #[must_use]
    pub fn from_nbt(nbt: &BorrowedNbtCompound<'_, '_>) -> Option<Self> {
        let Some(recipes) = nbt.list(RECIPES_TAG) else {
            return Some(Self::new());
        };
        let Some(recipes) = recipes.compounds() else {
            return recipes.empty().then(Self::new);
        };
        recipes
            .into_iter()
            .map(|offer| MerchantOffer::from_nbt(&offer))
            .collect::<Option<Vec<_>>>()
            .map(Self)
    }
}

impl Deref for MerchantOffers {
    type Target = Vec<MerchantOffer>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for MerchantOffers {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl FromIterator<MerchantOffer> for MerchantOffers {
    fn from_iter<I: IntoIterator<Item = MerchantOffer>>(iter: I) -> Self {
        Self(iter.into_iter().collect())
    }
}

impl WriteTo for MerchantOffers {
    /// Vanilla `MerchantOffers.STREAM_CODEC`.
    fn write(&self, writer: &mut impl Write) -> io::Result<()> {
        let len = i32::try_from(self.len()).map_err(io::Error::other)?;
        VarInt(len).write(writer)?;
        for offer in self.iter() {
            offer.write(writer)?;
        }
        Ok(())
    }
}
