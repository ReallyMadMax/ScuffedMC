//! Vanilla `/save-all [flush]`.
//!
//! Steel writes saves in the background, so the command suspends: it waits for a save
//! that is already writing, starts its own at the tick safe point, and with `flush` reports
//! only once every write has landed.

use steel_utils::Identifier;
use steel_utils::translations::{
    COMMANDS_SAVE_FAILED, COMMANDS_SAVE_SAVING, COMMANDS_SAVE_SUCCESS,
};
use text_components::TextComponent;
use tokio::sync::oneshot;

use super::super::{
    brigadier::{CommandNodeBuilder, CommandSyntaxError},
    execution::{
        CommandResultSuspension, CommandResultSuspensionPoll, CommandSource,
        CommandSuspensionOrder, SteelCommandContext, SteelCommandRuntime, literal,
    },
    registration::CommandRegistration,
};

pub(super) fn registration() -> CommandRegistration<CommandSource> {
    CommandRegistration::new(Identifier::vanilla_static("save-all"), |_| command())
}

fn command() -> CommandNodeBuilder<CommandSource, SteelCommandRuntime> {
    literal("save-all")
        .executes_suspended(|context| start_save(context, false))
        .then(literal("flush").executes_suspended(|context| start_save(context, true)))
}

#[expect(
    clippy::unnecessary_wraps,
    reason = "Command executors use a shared fallible callback signature."
)]
fn start_save(
    context: &SteelCommandContext<CommandSource>,
    flush: bool,
) -> Result<SaveAllSuspension, CommandSyntaxError> {
    let source = context.source().clone();
    source.send_success(&TextComponent::from(&COMMANDS_SAVE_SAVING), false);
    Ok(SaveAllSuspension {
        source,
        flush,
        writing: None,
    })
}

struct SaveAllSuspension {
    source: CommandSource,
    flush: bool,
    /// The started save's result, once a save was started.
    writing: Option<oneshot::Receiver<bool>>,
}

impl SaveAllSuspension {
    fn finish(&self, success: bool) -> CommandResultSuspensionPoll {
        if success {
            self.source
                .send_success(&TextComponent::from(&COMMANDS_SAVE_SUCCESS), true);
            CommandResultSuspensionPoll::Ready(Ok(1))
        } else {
            self.source
                .send_failure(TextComponent::from(&COMMANDS_SAVE_FAILED));
            CommandResultSuspensionPoll::Ready(Ok(0))
        }
    }
}

impl CommandResultSuspension for SaveAllSuspension {
    fn order(&self) -> CommandSuspensionOrder {
        CommandSuspensionOrder::Global
    }

    fn poll(&mut self) -> CommandResultSuspensionPoll {
        let Some(writing) = &mut self.writing else {
            let Some(writing) = self.source.server().start_save_everything() else {
                // Wait for the save that is still writing, then save again.
                return CommandResultSuspensionPoll::Pending;
            };
            if !self.flush {
                // Vanilla's save without flush also returns once its writes are scheduled.
                return self.finish(true);
            }
            self.writing = Some(writing);
            return CommandResultSuspensionPoll::Pending;
        };
        match writing.try_recv() {
            Ok(success) => self.finish(success),
            Err(oneshot::error::TryRecvError::Empty) => CommandResultSuspensionPoll::Pending,
            Err(oneshot::error::TryRecvError::Closed) => self.finish(false),
        }
    }

    fn cancel(&mut self) {
        // A started save keeps writing: it holds its own chunk and player guards.
        self.writing = None;
    }
}
