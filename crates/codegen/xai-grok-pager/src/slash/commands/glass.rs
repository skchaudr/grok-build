//! `/glass`: let the terminal's own transparency show through the page, live and saved.

use crate::app::actions::Action;
use crate::slash::command::{CommandExecCtx, CommandResult, SlashCommand, slash_meta};
use crate::slash::{ModeSupport, Remedy};

pub struct GlassCommand;

impl SlashCommand for GlassCommand {
    slash_meta! {
        name: "glass",
        description: "Turn the glass (see-through) background on/off",
        usage: "/glass",
        mode_support: ModeSupport::FullscreenOnly(Remedy::SwitchMode {
            why: "minimal already draws on your terminal's own background",
        }),
    }

    fn run(&self, _ctx: &mut CommandExecCtx, _args: &str) -> CommandResult {
        CommandResult::Action(Action::SetGlass(!crate::theme::glass::enabled()))
    }
}
