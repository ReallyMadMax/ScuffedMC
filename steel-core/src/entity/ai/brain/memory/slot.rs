use super::value::ErasedMemoryValue;

/// Vanilla `MemorySlot.NEVER_EXPIRE`: the time to live of a memory without expiry.
pub(crate) const NEVER_EXPIRE: i64 = i64::MAX;

/// One registered memory and its remaining lifetime.
pub(in crate::entity::ai::brain) struct MemorySlot {
    value: Option<Box<dyn ErasedMemoryValue>>,
    time_to_live: i64,
}

impl MemorySlot {
    pub(in crate::entity::ai::brain) const fn new() -> Self {
        Self {
            value: None,
            time_to_live: NEVER_EXPIRE,
        }
    }

    /// Counts an expiring memory down, clearing it once its time to live is used up.
    pub(in crate::entity::ai::brain) fn tick(&mut self) {
        if !self.has_value() || !self.can_expire() {
            return;
        }

        if self.has_expired() {
            self.clear();
        } else {
            self.time_to_live -= 1;
        }
    }

    pub(in crate::entity::ai::brain) fn set(
        &mut self,
        value: Box<dyn ErasedMemoryValue>,
        time_to_live: i64,
    ) {
        self.value = Some(value);
        self.time_to_live = time_to_live;
    }

    pub(in crate::entity::ai::brain) fn clear(&mut self) {
        self.value = None;
        self.time_to_live = NEVER_EXPIRE;
    }

    pub(in crate::entity::ai::brain) const fn has_value(&self) -> bool {
        self.value.is_some()
    }

    pub(in crate::entity::ai::brain) fn value(&self) -> Option<&dyn ErasedMemoryValue> {
        self.value.as_deref()
    }

    pub(in crate::entity::ai::brain) const fn can_expire(&self) -> bool {
        self.time_to_live != NEVER_EXPIRE
    }

    const fn has_expired(&self) -> bool {
        self.time_to_live <= 0
    }

    pub(in crate::entity::ai::brain) const fn time_to_live(&self) -> i64 {
        self.time_to_live
    }
}
