//! BuildCraft Community Edition for Horizon. The entry point only hands each subsystem its
//! registration and its hooks; `ARCHITECTURE.md` says what lives where.
//!
//! R0 holds the foundation and the first slice: the redstone and the Stirling engine, Minecraft
//! Joules, and wooden and stone item pipes.

pub mod commands;
pub mod energy;
pub mod gui;
pub mod mj;
pub mod transport;
pub mod util;

use mod_api::*;

#[derive(Default)]
struct BuildCraft;

#[mod_api::horizon_mod]
impl Hooks for BuildCraft {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let ready = energy::register(r).and_then(|()| transport::register(r));
        ready.unwrap_or_else(|error| panic!("buildcraft: {error}"));
    }

    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        commands::register(event);
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
        commands::run(host, event)
    }

    /// The engine items place their block here: three of the five live in another namespace than
    /// the block, so an item's `block` field cannot name it.
    fn use_item_on_block(&self, host: HostSide<'_>, event: &mut UseItemOnBlockEvent<'_>) -> Flow {
        energy::use_item_on_block(host, event)
    }

    /// The pipe manager learns of every pipe that appears or goes, however it was put there.
    fn block_changed(&self, level: &dyn LevelHost, event: &mut BlockChangedEvent) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let name = event.dimension.key().id();
        let pipe = (event.new.block() == transport::block_key()).then(|| {
            let kind = transport::kind_index(level, event.new);
            let mask = transport::mask_of(|key| level.state_property(event.new, key).map(str::to_owned));
            (kind, mask)
        });
        transport::block_changed(name, pos, pipe);
    }

    /// A pipe broken whole drops its parts with itself (`transport::plug`).
    fn block_drops(&self, level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        transport::plug::edit::drops(level, event)
    }

    /// Every pipe of a level advances once here.
    fn level_tick_post(&self, side: HostSide<'_>, event: &mut LevelTickPostEvent) {
        let HostSide::Server(host) = side else { return };
        let level = event.level;
        let Some(name) = level.dimension().id(&*host) else { return };
        transport::tick(host, level, &name);
    }

    /// A player is sent a chunk: the items in its pipes go with it.
    fn chunk_sent(&self, host: &mut dyn ServerHost, event: &mut ChunkSentEvent) {
        transport::chunk_sent(host, event.chunk.level(), event.chunk.pos(), event.player);
    }

    fn chunk_unload(&self, _: &mut dyn ServerHost, event: &mut ChunkUnloadEvent<'_>) {
        transport::chunk_unloaded(event.dimension, event.chunk);
    }

    fn level_unload(&self, host: &mut dyn ServerHost, event: &mut LevelUnloadEvent<'_>) {
        transport::level_unload(host, event.dimension);
    }

    /// Before the world's last save, so that it holds the items in the pipes.
    fn server_stopping(&self, host: &mut dyn ServerHost, _: &mut ServerStoppingEvent) {
        transport::stopping(host);
    }

    fn server_stopped(&self, _: &mut dyn ServerHost, _: &mut ServerStoppedEvent) {
        transport::stopped();
        energy::reset();
    }

    fn client_level_load(&self, _: &mut dyn ClientHost, _: &mut ClientLevelLoadEvent<'_>) {
        transport::client::reset();
        transport::plug::render::reset();
        gui::reset();
    }

    fn client_level_unload(&self, _: &mut dyn ClientHost, _: &mut ClientLevelUnloadEvent<'_>) {
        transport::client::reset();
        transport::plug::render::reset();
        energy::reset();
    }

    fn client_tick_post(&self, _: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        transport::client::tick();
        gui::tick();
    }

    fn client_chunk_unload(&self, _: &mut dyn ClientHost, event: &mut ClientChunkUnloadEvent<'_>) {
        transport::client::forget_chunk((event.chunk[0], event.chunk[1]));
        transport::plug::render::forget_chunk((event.chunk[0], event.chunk[1]));
    }

    /// The models the pipes' parts are drawn with, each turned to every face at baking.
    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        transport::plug::render::standalone_models(&mut event.forms);
    }

    fn model_baking_completed(&self, host: &mut dyn ClientHost, _: &mut ModelBakingCompletedEvent) {
        transport::plug::render::baked(host);
    }

    /// The part of a pipe the crosshair is on is outlined by itself, in place of the block's outline.
    fn block_highlight(&self, host: &dyn ClientHost, event: &mut BlockHighlightEvent) -> Flow {
        let part = (event.state.block() == transport::block_key())
            .then(|| transport::plug::render::selection(host, event.pos, event.state))
            .flatten();
        match part {
            Some((target, boxes)) => {
                transport::plug::render::remember(event.pos, target, boxes);
                Flow::Cancel
            }
            None => {
                transport::plug::render::forget();
                Flow::Continue
            }
        }
    }

    fn submit_custom_geometry(&self, _: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        transport::plug::render::outline(event);
    }

    /// `/bc lag <ticks>` typed by the player, answered on the client: how far behind the server
    /// the items in pipes are drawn.
    fn client_chat(&self, _: &mut dyn ClientHost, event: &mut ClientChatEvent<'_>) -> Flow {
        let lag = event.message.trim().strip_prefix("/bc lag").map(str::trim).and_then(|word| word.trim().parse::<i64>().ok());
        match lag {
            Some(lag) => {
                transport::client::set_lag(lag);
                Flow::Cancel
            }
            None => Flow::Continue,
        }
    }
}
