//! BuildCraft Community Edition for Horizon. The entry point only hands each subsystem its
//! registration and its hooks; `docs/architecture.md` says what lives where.
//!
//! R0 holds the foundation and the first slice: the redstone and the Stirling engine, Minecraft
//! Joules, and wooden and stone item pipes.

pub mod commands;
pub mod builders;
pub mod chunkload;
pub mod compat;
pub mod config;
pub mod core;
pub mod energy;
pub mod factory;
pub mod fluid;
pub mod gui;
pub mod guide;
pub mod inventory;
pub mod mj;
pub mod robotics;
pub mod silicon;
pub mod statement;
pub mod transport;
pub mod util;
pub mod worldgen;

use mod_api::*;

#[derive(Default)]
struct BuildCraft;

#[mod_api::horizon_mod]
impl Hooks for BuildCraft {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        config::register(r);
        let ready = energy::register(r).and_then(|()| transport::register(r));
        let ready = ready.and_then(|()| core::register(r));
        let ready = ready.and_then(|()| silicon::register(r));
        let ready = ready.and_then(|()| gui::register(r));
        guide::register(r);
        compat::hud::register(r);
        let ready = ready.and_then(|()| inventory::debug::register(r));
        let ready = ready.and_then(|()| fluid::register(r));
        let ready = ready.and_then(|()| factory::register(r));
        let ready = ready.and_then(|()| factory::pump::register(r));
        let ready = ready.and_then(|()| factory::workbench::register(r));
        let ready = ready.and_then(|()| factory::chute::register(r));
        let ready = ready.and_then(|()| chunkload::register(r));
        let ready = ready.and_then(|()| statement::register(r));
        silicon::gate::register(r);
        let ready = ready.and_then(|()| builders::register(r));
        let ready = ready.and_then(|()| builders::quarry::register(r));
        let ready = ready.and_then(|()| builders::filler::register(r));
        let ready = ready.and_then(|()| builders::replacer::register(r));
        let ready = ready.and_then(|()| robotics::zone::register(r));
        let ready = ready.and_then(|()| core::list::register(r));
        let ready = ready.and_then(|()| robotics::requester::register(r));
        // Every package has now declared its menus: give each its `SlotRules` part.
        gui::menu::register(r);
        let ready = ready.and_then(|()| compat::register(r));
        let ready = ready.and_then(|()| robotics::register(r));
        worldgen::register(r);
        ready.unwrap_or_else(|error| panic!("buildcraft: {error}"));
    }

    fn entity_tick_listened(&self, _: &mut dyn ServerHost, event: &mut EntityTickListenedEvent) {
        robotics::tick_listened(event);
    }

    fn entity_tick_pre(&self, host: &mut dyn ServerHost, event: &mut EntityTickPreEvent<'_>) -> Flow {
        robotics::tick_pre(host, event)
    }

    fn entity_join_level(&self, host: &mut dyn ServerHost, event: &mut EntityJoinLevelEvent<'_>) -> Flow {
        fluid::boat::joined(event);
        robotics::joined(host, event)
    }

    fn entity_leave_level(&self, host: &mut dyn ServerHost, event: &mut EntityLeaveLevelEvent<'_>) {
        fluid::boat::left(event);
        robotics::left(host, event);
    }

    fn entity_size(&self, host: &dyn Host, event: &mut EntitySizeEvent<'_>) {
        robotics::size(host, event);
    }

    // 机器人加入时已设置 PersistenceRequired，并由 entity_tick_pre 取消
    // 原生生物 tick。无需为世界中的每个生物订阅一次距离消失检查。
    fn living_drops(&self, host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) -> Flow {
        robotics::drops(host, event);
        Flow::Continue
    }

    fn living_incoming_damage(
        &self,
        level: &mut dyn LevelRandomHost,
        event: &mut LivingIncomingDamageEvent<'_>,
    ) -> Flow {
        robotics::living_incoming_damage(level, event)
    }

    fn entity_interact(&self, host: HostSide<'_>, event: &mut EntityInteractEvent<'_>) -> Option<InteractionResult> {
        robotics::interact(host, event)
    }

    fn register_entity_renderers(&self, _: &RegistrationContext, event: &mut RegisterEntityRenderersEvent<'_>) {
        event.renderers.register(robotics::entity::KIND.to_owned(), robotics::render::renderer());
    }

    /// The item component a fluid container keeps its fluid in (`fluid::items`).
    fn component_types(&self, _: &RegistrationContext, event: &mut ComponentTypesEvent<'_>) {
        fluid::component_types(event);
        event.types.push(silicon::tables::CELL.to_owned());
    }

    /// The still and flowing sprites of BCCE's fluids, at every resource load.
    fn register_fluid_models(&self, _: &RegistrationContext, event: &mut RegisterFluidModelsEvent<'_>) {
        fluid::declare::register_models(event);
    }

    /// A fluid container in a hand against the tanks of a machine, ending the click on both sides.
    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        commands::register(event);
    }

    fn register_render_pipelines(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterRenderPipelinesEvent<'_>,
    ) {
        core::marker::client::register_pipelines(event);
        builders::ghost::register_pipelines(event);
    }

    fn client_setup(&self, host: &mut dyn ClientHost, _: &mut ClientSetupEvent) {
        core::marker::client::resolve_pipelines(host);
        builders::ghost::resolve(host);
    }

    fn client_resources_reloaded(&self, host: &mut dyn ClientHost, _: &mut ClientResourcesReloadedEvent) {
        core::marker::client::resolve_pipelines(host);
        builders::ghost::resolve(host);
    }

    /// The item models ask for BCCE's numeric properties (`map_type`, `used`, robot board/charge).
    fn register_range_select_item_model_property(
        &self,
        _: &RegistrationContext,
        event: &mut RegisterRangeSelectItemModelPropertyEvent<'_>,
    ) {
        core::register_model_properties(event);
        builders::items::register_model_properties(event);
        robotics::register_model_properties(event);
        event.properties.push(silicon::tables::recipes::PROPERTY.into());
    }

    fn item_model_range_property(&self, _: &dyn ClientHost, event: &mut ItemModelRangePropertyEvent<'_>) {
        core::model_property(event);
        builders::items::model_property(event);
        robotics::model_property(event);
        if event.property == silicon::tables::recipes::PROPERTY { event.value = silicon::tables::recipes::board(event.stack).color_value(); }
    }

    /// The robotics creative tab's robot stacks carry per-board and per-charge custom data.
    fn build_creative_mode_tab_contents(
        &self,
        host: &mut dyn ClientHost,
        event: &mut BuildCreativeModeTabContentsEvent<'_>,
    ) {
        robotics::creative_tab_contents(host, event);
        silicon::tables::recipes::creative(host,event);
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
        commands::run(host, event)
    }

    /// The engine items place their block here: three of the five live in another namespace than
    /// the block, so an item's `block` field cannot name it.
    fn use_item_on_block(&self, host: HostSide<'_>, event: &mut UseItemOnBlockEvent<'_>) -> Flow {
        energy::use_item_on_block(host, event)
    }

    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        factory::pump::protect(host, event.pos)
    }

    /// A brush asks for the clicks a bed, a sign, a shulker box or a banner would answer itself.
    fn right_click_item(&self, mut host: HostSide<'_>, event: &mut RightClickItemEvent<'_>) -> Flow {
        let side = match &mut host {
            HostSide::Client(host) => HostSide::Client(&mut **host),
            HostSide::Server(host) => HostSide::Server(&mut **host),
        };
        if matches!(fluid::items::pick_up_spout(side, event), Flow::Cancel) { return Flow::Cancel; }
        builders::filler::planner::connector(host, event)
    }

    fn right_click_block(&self, host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
        // Package 01's brush, then package 05's buckets.
        match host {
            HostSide::Client(host) => {
                if robotics::zone::click(HostSide::Client(&mut *host), event) { return Flow::Cancel; }
                if matches!(core::right_click_block(HostSide::Client(&mut *host), event), Flow::Cancel) {
                    return Flow::Cancel;
                }
                if matches!(robotics::right_click_block(HostSide::Client(&mut *host), event), Flow::Cancel) {
                    return Flow::Cancel;
                }
                if matches!(factory::pump::click(HostSide::Client(&mut *host), event), Flow::Cancel) { return Flow::Cancel; }
                if factory::workbench::claim(host, event) { return Flow::Cancel; }
                if factory::chute::claim(host, event) { return Flow::Cancel; }
                if matches!(factory::right_click_block(HostSide::Client(&mut *host), event), Flow::Cancel) {
                    return Flow::Cancel;
                }
                if matches!(silicon::right_click_block(HostSide::Client(&mut *host), event), Flow::Cancel) {
                    return Flow::Cancel;
                }
                if matches!(builders::quarry::items::control(HostSide::Client(&mut *host), event), Flow::Cancel) { return Flow::Cancel; }
                if matches!(builders::quarry::construction::click(HostSide::Client(&mut *host), event), Flow::Cancel) { return Flow::Cancel; }
                if matches!(builders::filler::claim(host, event), Flow::Cancel) { return Flow::Cancel; }
                if matches!(builders::right_click_block(HostSide::Client(&mut *host), event), Flow::Cancel) {
                    return Flow::Cancel;
                }
                if silicon::gate::claim(host, event) { return Flow::Cancel; }
                if transport::plug::render::claim(host, event) { return Flow::Cancel; }
                if compat::screen::claim(host, event) { return Flow::Cancel; }
                if transport::power::claim_wrench(HostSide::Client(&mut *host), event) {
                    return Flow::Cancel;
                }
                fluid::util::right_click_block(HostSide::Client(host), event)
            }
            HostSide::Server(host) => {
                if robotics::zone::click(HostSide::Server(&mut *host), event) { return Flow::Cancel; }
                if matches!(core::right_click_block(HostSide::Server(&mut *host), event), Flow::Cancel) {
                    return Flow::Cancel;
                }
                if matches!(robotics::right_click_block(HostSide::Server(&mut *host), event), Flow::Cancel) {
                    return Flow::Cancel;
                }
                if matches!(factory::pump::click(HostSide::Server(&mut *host), event), Flow::Cancel) { return Flow::Cancel; }
                if matches!(factory::right_click_block(HostSide::Server(&mut *host), event), Flow::Cancel) {
                    return Flow::Cancel;
                }
                if matches!(silicon::right_click_block(HostSide::Server(&mut *host), event), Flow::Cancel) {
                    return Flow::Cancel;
                }
                if matches!(builders::quarry::items::control(HostSide::Server(&mut *host), event), Flow::Cancel) { return Flow::Cancel; }
                if matches!(builders::quarry::construction::click(HostSide::Server(&mut *host), event), Flow::Cancel) { return Flow::Cancel; }
                if matches!(builders::right_click_block(HostSide::Server(&mut *host), event), Flow::Cancel) {
                    return Flow::Cancel;
                }
                fluid::util::right_click_block(HostSide::Server(host), event)
            }
        }
    }

    /// The pipe manager learns of every pipe that appears or goes, however it was put there.
    fn block_changed(&self, level: &dyn LevelHost, event: &mut BlockChangedEvent) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let name = event.dimension.key().id();
        robotics::zone::block_changed(&name,pos);
        core::marker::block_changed(&name, pos, event.old, event.new);
        chunkload::block_changed(&name, pos, event.old, event.new);
        let pipe = (event.new.block() == transport::block_key()).then(|| {
            let kind = transport::kind_index(level, event.new);
            let mask = transport::mask_of(|key| level.state_property(event.new, key).map(str::to_owned));
            (kind, mask)
        });
        transport::block_changed(name, pos, pipe);
        let power_kind = (event.new.block() == transport::block_key())
            .then(|| transport::kind_named(level.state_property(event.new, "kind").unwrap_or_default()));
        transport::power::block_changed(name, pos, power_kind);
        robotics::block_changed(name, pos, pipe.is_some());
        factory::block_changed(name, pos, event.old, event.new);
        factory::pump::changed(name, pos, event.old, event.new);
        factory::workbench::changed(name, pos, event.old, event.new);
        factory::chute::changed(name, pos, event.old, event.new);
        energy::block_changed(name, pos, event.old, event.new);
        builders::builder::block_changed(name, pos);
        silicon::block_changed(&name, pos, event.old, event.new);
        builders::quarry::world::changed(name,pos,event.old,event.new);
    }

    fn block_spread(&self, level: &dyn LevelHost, event: &mut BlockSpreadEvent<'_>) -> Flow {
        fluid::declare::spread(level, event)
    }

    /// A pipe broken whole drops its parts with itself (`transport::plug`).
    fn block_drops(&self, level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        builders::quarry::items::drops(level,event);
        transport::plug::edit::drops(level, event)
    }

    /// Every pipe of a level advances once here.
    fn level_tick_post(&self, side: HostSide<'_>, event: &mut LevelTickPostEvent) {
        let HostSide::Server(host) = side else { return };
        let level = event.level;
        let Some(name) = level.dimension().id(&*host) else { return };
        if name=="minecraft:overworld" { robotics::profile::mark(host,"level_begin"); }
        transport::tick(host, level, &name);
        if name=="minecraft:overworld" { robotics::profile::mark(host,"transport"); }
        energy::tick(host, level, &name);
        compat::hud::tick(host, level, &name);
        fluid::level_tick_post(host, level);
        fluid::boat::tick(host, level, &name);
        worldgen::oil_spot::tick(host, level, &name);
        factory::tick(host, level, &name);
        factory::pump::tick(host, level, &name);
        factory::workbench::tick(host, level, &name);
        factory::chute::tick(host, level, &name);
        builders::tick(host);
        builders::quarry::world::tick(host,level,&name);
        core::marker::tick(host, level, &name);
        chunkload::tick(host, level, &name);
        statement::level_tick_post(host, level, &name);
        silicon::level_tick_post(host, level, &name);
        if name=="minecraft:overworld" { robotics::profile::mark(host,"other"); }
        robotics::level_tick_post(host, level, &name);
        robotics::zone::tick(host,level,&name);
        robotics::requester::tick(host,level,&name);
        robotics::profile::end(host,&name);
    }

    fn level_load(&self, host: &mut dyn ServerHost, event: &mut LevelLoadEvent<'_>) {
        core::marker::level_loaded(host, event.dimension);
        chunkload::loaded(host, event.dimension);
        let now = host.level(event.dimension).and_then(|level| level.game_time(&*host)).unwrap_or(0);
        robotics::level_loaded(host, event.dimension, now);
        builders::level_loaded(host, event.dimension);
    }

    /// A level is about to be saved: the engines' table state goes into their block entities.
    fn level_save(&self, host: &mut dyn ServerHost, event: &mut LevelSaveEvent<'_>) {
        energy::save_level(host, event.dimension);
        robotics::level_save(host, event.dimension);
    }

    /// The server's data tables were built (first open or `/reload`): the engine fuel list is
    /// read again from the item registry and its data-pack components.
    fn add_server_reload_listeners(&self, _: &dyn Host, e: &mut AddServerReloadListenersEvent<'_>) {
        factory::machine_recipe::register(e);
    }

    fn tags_updated(&self, host: HostSide<'_>, event: &mut TagsUpdatedEvent) {
        silicon::tags_updated();
        if let HostSide::Server(h)=&host {core::list::reload(&**h);}
        if matches!(&host, HostSide::Server(_)) {
            factory::recipes_reloaded();
            factory::workbench::reload();
        }
        energy::tags_updated(host, event);
    }

    /// A player is sent a chunk: the items in its pipes go with it.
    fn chunk_sent(&self, host: &mut dyn ServerHost, event: &mut ChunkSentEvent) {
        transport::chunk_sent(host, event.chunk.level(), event.chunk.pos(), event.player);
    }

    fn chunk_unwatch(&self, host: &mut dyn ServerHost, event: &mut ChunkUnwatchEvent) {
        factory::hot::unwatch(host, event.chunk);
        factory::hot::miner_unwatch(host, event.chunk);
    }

    fn chunk_load(&self, _: &mut dyn ServerHost, event: &mut ChunkLoadEvent<'_>) {
        robotics::zone::changed(event.dimension,event.chunk);
    }

    fn chunk_unload(&self, _: &mut dyn ServerHost, event: &mut ChunkUnloadEvent<'_>) {
        robotics::zone::changed(event.dimension,event.chunk);
        robotics::requester::forget(Some(event.dimension),Some(event.chunk));
        robotics::driver::forget_sides(event.dimension);
        transport::chunk_unloaded(event.dimension, event.chunk);
        energy::chunk_unloaded(event.dimension, event.chunk);
        builders::builder::chunk_unloaded(event.dimension, event.chunk);
        silicon::chunk_unloaded(event.dimension, event.chunk);
        factory::chunk_unloaded(event.dimension, event.chunk);
        factory::pump::forget(Some(event.dimension), Some(event.chunk));
        builders::quarry::world::unload(event.dimension,Some(event.chunk));
        factory::workbench::forget(Some(event.dimension), Some(event.chunk));
        factory::chute::forget(Some(event.dimension), Some(event.chunk));
    }

    fn level_unload(&self, host: &mut dyn ServerHost, event: &mut LevelUnloadEvent<'_>) {
        transport::level_unload(host, event.dimension);
        energy::level_gone(event.dimension);
        fluid::level_unload(&event.dimension);
        factory::unloaded(Some(&event.dimension));
        factory::pump::forget(Some(&event.dimension), None);
        chunkload::unloaded(host, event.dimension);
        builders::quarry::world::unload(event.dimension,None);
        factory::workbench::forget(Some(&event.dimension), None);
        factory::chute::forget(Some(&event.dimension), None);
        statement::unloaded(event.dimension);
        core::marker::unloaded(event.dimension);
        silicon::level_unloaded(event.dimension);
        robotics::level_unloaded(&event.dimension);
    }

    fn register_configs(&self, side: HostSide<'_>, event: &mut RegisterConfigsEvent<'_>) {
        config::register_world(side, event);
    }

    fn config_loading(&self, _: HostSide<'_>, event: &mut ConfigLoadingEvent<'_>) {
        config::world_loaded(event.config);
    }

    fn server_about_to_start(&self, host: &mut dyn ServerHost, _: &mut ServerAboutToStartEvent) {
        fluid::boat::reset();
        config::start(host);
    }

    fn setting_changed(&self, host: &mut dyn ClientHost, _: &mut SettingChangedEvent<'_>) {
        config::load(host);
    }

    fn key_mapping_pre(&self, _: &mut dyn ClientHost, event: &mut KeyMappingPreEvent<'_>) -> Flow {
        if event.pressed && event.mapping == "buildcraft:open_configuration" {
            config::command("bc config");
            return Flow::Cancel;
        }
        Flow::Continue
    }

    /// Before the world's last save, so that it holds the items in the pipes.
    fn server_stopping(&self, host: &mut dyn ServerHost, _: &mut ServerStoppingEvent) {
        factory::hot::flush(host);
        factory::hot::miner_stop(host);
        transport::stopping(host);
        robotics::server_stopping(host);
        energy::save_all(host);
        silicon::save_all(host);
        builders::flush(host);
    }

    fn server_stopped(&self, _: &mut dyn ServerHost, _: &mut ServerStoppedEvent) {
        transport::stopped();
        energy::server_reset();
        compat::hud::stopped();
        gui::stopped();
        fluid::stopped();
        worldgen::oil_spot::reset();
        factory::unloaded(None);
        factory::pump::forget(None, None);
        factory::workbench::forget(None, None);
        factory::chute::forget(None, None);
        chunkload::reset();
        core::marker::reset();
        statement::stopped();
        silicon::gate::reset();
        silicon::server_stopped();
        robotics::server_stopped();
        robotics::zone::reset_server();
        robotics::requester::forget(None,None);
        core::list::reset();
        builders::reset();
        builders::quarry::world::reset();
        builders::filler::planner::reset();
        builders::replacer::reset();
    }

    /// Record the advancement criteria the game granted (the tests' `bc advancement`).
    fn player_advancement_progress(&self, _: &mut dyn ServerHost, event: &mut PlayerAdvancementProgressEvent<'_>) {
        core::marker::record_advancement(event.advancement, event.criterion, event.progress_type == ProgressType::Grant);
    }

    fn client_level_load(&self, host: &mut dyn ClientHost, _: &mut ClientLevelLoadEvent<'_>) {
        config::load(host);
        config::entering();
        compat::hud::reset();
        transport::client::reset();
        transport::reach::reset();
        transport::fluid::client::reset();
        transport::power::client::reset();
        transport::plug::render::reset();
        gui::reset();
        guide::reset();
        fluid::client_level();
        robotics::client_reset();
        robotics::zone::reset();
        energy::client_reset();
        factory::client_level();
        factory::pump::render::forget(None);
        builders::library::client_reset();
        builders::ghost::client_reset();
        builders::quarry::render::reset();
        builders::builder_gui::client_reset();
    }

    /// A menu of ours opens: the client is told which opening it is (`gui::menu`).
    fn menu_extra_data(&self, host: &mut dyn ServerHost, event: &mut MenuExtraDataEvent<'_>) -> Option<Vec<u8>> {
        gui::menu::extra_data(host, event)
    }

    /// A menu a mod opened closed: the pipe menus forget which window was theirs.
    fn menu_closed(&self, host: &mut dyn ServerHost, event: &mut MenuClosedEvent) {
        transport::menu::closed(host, event);
        silicon::gate::closed(event);
        builders::filler::planner::close(event);
        core::list::close(event);
        robotics::zone::close(event.uuid);
    }

    fn client_level_unload(&self, _: &mut dyn ClientHost, _: &mut ClientLevelUnloadEvent<'_>) {
        compat::hud::reset();
        transport::client::reset();
        transport::reach::reset();
        transport::fluid::client::reset();
        transport::power::client::reset();
        transport::behaviour::reset_client();
        transport::menu::reset_cursor();
        transport::plug::render::reset();
        energy::client_reset();
        gui::reset();
        guide::reset();
        fluid::client_level();
        core::marker::client_reset();
        factory::client_level();
        factory::pump::render::forget(None);
        robotics::client_reset();
        robotics::zone::reset();
        builders::library::client_reset();
        builders::ghost::client_reset();
        builders::quarry::render::reset();
        builders::builder_gui::client_reset();
    }

    fn player_container_open(&self, _: &mut dyn ServerHost, event: &mut PlayerContainerOpenEvent<'_>) {
        if let Some(pos) = event.pos {
            builders::builder::container_opened(event.dimension, pos, event.player, event.menu);
            builders::replacer::session(event.dimension, pos, event.player, event.menu, true);
        }
    }

    fn player_container_close(&self, _: &mut dyn ServerHost, event: &mut PlayerContainerCloseEvent<'_>) {
        if event.menu == robotics::zone::MENU { robotics::zone::close(event.player); }
        if let Some(pos) = event.pos {
            builders::builder::container_closed(event.dimension, pos, event.player, event.menu);
            builders::replacer::session(event.dimension, pos, event.player, event.menu, false);
        }
    }

    /// The GUI framework's share of the screen hooks: each takes the input only while one of its
    /// menus is on screen (`gui`). A taken input is cancelled.
    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        // “?”按钮可能压在面板上沿，先于各菜单取走点击。
        if guide::click(event.screen, event.button) { return Flow::Cancel; }
        if robotics::zone::pressed(event) { return Flow::Cancel; }
        if core::list::click(host,event.screen,event.button){return Flow::Cancel;}
        if builders::filler::planner::click(host, event.screen, event.button) { return Flow::Cancel; }
        if config::click(host, event.screen) { return Flow::Cancel; }
        if builders::builder_gui::mouse_pressed(host, event.screen, event.button) {
            return Flow::Cancel;
        }
        if gui::mouse_pressed(host, event.screen, event.button, event.modifiers) {
            return Flow::Cancel;
        }
        if transport::menu::screen_press(host, event.screen, event.button) {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        if guide::release(event.screen) { return Flow::Cancel; }
        if robotics::zone::released(event) { return Flow::Cancel; }
        if builders::builder_gui::mouse_released(event.screen, event.button) {
            return Flow::Cancel;
        }
        if gui::mouse_released(host, event.screen, event.button, event.modifiers) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        if guide::drag(event.screen) { return Flow::Cancel; }
        if robotics::zone::dragged(event) { return Flow::Cancel; }
        if builders::builder_gui::mouse_dragged(event.screen, event.button, event.delta) {
            return Flow::Cancel;
        }
        if gui::mouse_dragged(host, event.screen, event.button, event.delta, event.modifiers) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if guide::scroll(event.screen, event.scroll[1]) { return Flow::Cancel; }
        if config::scroll(host, event.screen, event.scroll[1]) { return Flow::Cancel; }
        if robotics::zone::scrolled(event) { return Flow::Cancel; }
        if gui::scrolled(host, event.screen, event.scroll, event.modifiers) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        if compat::screen::key(event.screen, event.key) { return Flow::Cancel; }
        if guide::key(event.screen, event.key) { return Flow::Cancel; }
        if config::key(host, event.screen, event.key) { return Flow::Cancel; }
        if robotics::zone::input(event.screen,event.key,None,event.modifiers){return Flow::Cancel;}
        if core::list::input(host,event.screen,event.key,None){return Flow::Cancel;}
        if gui::key(host, event.screen, event.key, event.repeat, event.modifiers) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        if compat::screen::character(event.screen, event.c) { return Flow::Cancel; }
        if guide::character(event.screen, event.c) { return Flow::Cancel; }
        if config::typed(host, event.screen, event.c) { return Flow::Cancel; }
        if robotics::zone::input(event.screen,"",Some(event.c),event.modifiers){return Flow::Cancel;}
        if core::list::input(host,event.screen,"",Some(event.c)){return Flow::Cancel;}
        if gui::character(host, event.screen, event.c, event.modifiers) { Flow::Cancel } else { Flow::Continue }
    }

    /// 账本、门的语句栏和“?”按钮画在窗口外，报给 JEI 一类的配方浏览器避让。
    fn screen_exclusion_areas(&self, host: &dyn ClientHost, event: &mut ScreenExclusionAreasEvent<'_>) {
        event.areas.extend(gui::outside(host, event.screen));
        event.areas.extend(guide::button(event.screen));
    }

    fn screen_closing(&self, _: &dyn ClientHost, _: &mut ScreenClosingEvent<'_>) {
        gui::closing();
        robotics::zone::closed();
        transport::menu::reset_cursor();
    }

    /// Behind a menu of ours, vanilla's own dark background in place of the game's fill.
    fn screen_transparent_background(&self, host: &dyn ClientHost, event: &mut ScreenTransparentBackgroundEvent<'_>) -> Flow {
        if gui::background(host, event) { Flow::Cancel } else { Flow::Continue }
    }

    /// A pipe menu opened without a block (its block state carries the pipe kind, not a menu
    /// type) draws its panel through the global screen hooks.
    fn screen_render_background(&self, host: &dyn ClientHost, event: &mut ScreenRenderBackgroundEvent<'_>) {
        transport::menu::render_background(host, event.draw, event.screen);
        builders::filler::planner::draw(host, event.draw, event.screen);
        core::list::draw(host,event.draw,event.screen);
    }

    /// Help outlines and ghost slots' highlight, over the host's slot items.
    fn screen_render_foreground(&self, host: &dyn ClientHost, event: &mut ScreenRenderForegroundEvent<'_>) {
        gui::foreground(host, event.draw, event.screen);
        robotics::zone::foreground(event.draw,event.screen);
    }

    fn screen_render_pre(&self, _: &dyn ClientHost, event: &mut ScreenRenderPreEvent<'_>) -> Flow {
        if guide::cover(event) { Flow::Cancel } else { Flow::Continue }
    }

    fn item_tooltip(&self, host: &dyn ClientHost, event: &mut ItemTooltipEvent<'_>) {
        guide::tooltip(host, event);
    }

    fn register_client_commands(&self, _: &mut dyn ClientHost, event: &mut RegisterClientCommandsEvent<'_>) {
        guide::commands(event);
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        compat::screen::overlay(host, event);
        guide::draw(host, event);
        config::draw(host, event.draw, event.screen);
    }

    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
        compat::hud::draw(host, event);
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        compat::hud::client_tick(host);
        config::tick(host);
        core::marker::client::refresh(host);
        transport::client::tick();
        transport::client::batch::expire(host);
        transport::fluid::client::tick();
        transport::power::client::tick();
        transport::menu::client_tick(host);
        gui::tick(host);
        guide::tick(host);
        fluid::client_tick_post(host);
        factory::client_tick(host);
        factory::pump::render::tick();
        robotics::client_tick(host);
        robotics::zone::client_tick(host);
        core::list::tick(host);
        builders::client_tick(host);
        builders::filler::planner::tick(host);
    }

    /// The shared blueprint preview under an item tooltip (BCCE's `BlueprintTooltipOverlay`).
    fn render_tooltip_pre(&self, _: &dyn ClientHost, event: &mut RenderTooltipPreEvent<'_>) -> Flow {
        builders::ghost::render_tooltip_pre(
            event.draw,
            event.stack,
            event.screen_width,
            event.screen_height,
            event.place,
        );
        Flow::Continue
    }

    /// The cursor stack after each predicted click, which a pipe menu's press sends with it (a
    /// menu opened without a block has no server-side menu handle to read it from).
    fn container_click_sent(&self, host: &dyn ClientHost, event: &mut ContainerClickSentEvent<'_>) {
        transport::menu::click_sent(host, event);
    }

    fn client_chunk_unload(&self, _: &mut dyn ClientHost, event: &mut ClientChunkUnloadEvent<'_>) {
        builders::ghost::forget_chunk(event.chunk);
        factory::client_chunk_unloaded(event.chunk);
        factory::pump::render::forget(Some(event.chunk));
        builders::quarry::render::forget(event.chunk);
        transport::client::forget_chunk((event.chunk[0], event.chunk[1]));
        transport::reach::forget_chunk((event.chunk[0], event.chunk[1]));
        transport::fluid::client::forget_chunk((event.chunk[0], event.chunk[1]));
        transport::power::client::forget_chunk((event.chunk[0], event.chunk[1]));
        transport::behaviour::forget_chunk((event.chunk[0], event.chunk[1]));
        transport::plug::render::forget_chunk((event.chunk[0], event.chunk[1]));
    }

    /// The models the pipes' parts are drawn with, each turned to every face at baking.
    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        transport::plug::render::standalone_models(&mut event.forms);
        transport::body::standalone_models(&mut event.forms);
        transport::power::render::standalone_models(&mut event.forms);
        builders::ghost::standalone_models(event);
        factory::distiller::render::standalone_models(&mut event.forms);
        robotics::render::forms(&mut event.forms);
    }

    fn model_baking_completed(&self, host: &mut dyn ClientHost, _: &mut ModelBakingCompletedEvent) {
        transport::plug::render::baked(host);
        transport::body::baked(host);
        transport::power::render::baked(host);
        factory::distiller::render::baked(host);
        robotics::render::baked(host);
    }

    /// The part of a pipe the crosshair is on is outlined by itself, in place of the block's outline.
    fn block_highlight(&self, host: &dyn ClientHost, event: &mut BlockHighlightEvent) -> Flow {
        let mine = (event.state.block() == transport::block_key())
            && transport::plug::render::aimed(host).is_some_and(|(pos, _, _)| pos == event.pos);
        if mine { Flow::Cancel } else { Flow::Continue }
    }

    fn submit_custom_geometry(&self, host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        transport::power::render::draw_straight(event);
        transport::client::batch::draw(event);
        transport::plug::render::outline(host, event);
        builders::ghost::custom_geometry(host, event);
    }

    /// A command the local player typed, before the server sees it: `/bc fluid alpha half|full`
    /// is answered here, since how a fluid surface is drawn is the client's own choice.
    /// `Flow::Cancel` is the hook's `ran`: the command was the mod's, so the server never sees it.
    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        // 普通玩家命令和服务端机器人命令不需要进入客户端诊断处理器。
        if (event.command.starts_with("bc robot cursor ") || event.command.starts_with("bc robot renders "))
            && robotics::commands::cursor(host, &event.command)
        {
            return Flow::Cancel;
        }
        if matches!(guide::command(event.command), Flow::Cancel) { return Flow::Cancel; }
        if config::command(event.command) { return Flow::Cancel; }
        if fluid::render::alpha_command(&event.command) {
            return Flow::Cancel;
        }
        Flow::Continue
    }

    /// Volume boxes after translucent terrain: their outline and mounted add-on handles.
    fn render_level_stage(&self, host: &dyn ClientHost, event: &mut RenderLevelStageEvent<'_>) {
        if event.stage == RenderLevelStage::AfterOpaqueBlocks {
            config::world_frame();
            factory::distiller::render::draw_bars(event.draw);
        }
        if event.stage == RenderLevelStage::AfterTranslucentBlocks {
            core::marker::client::render_boxes(host, event.draw);
            builders::scan_visual::render_boxes(host, event.draw);
        }
    }

    /// `/bc lag <ticks>` typed by the player, answered on the client: how far behind the server
    /// the items in pipes are drawn.
    fn client_chat(&self, _: &mut dyn ClientHost, event: &mut ClientChatEvent<'_>) -> Flow {
        let lag = event.message.trim().strip_prefix("bc lag").map(str::trim).and_then(|word| word.trim().parse::<i64>().ok());
        match lag {
            Some(lag) => {
                transport::client::set_lag(lag);
                Flow::Cancel
            }
            None => Flow::Continue,
        }
    }
}
