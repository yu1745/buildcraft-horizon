//! The robot's entity capabilities: its four cargo slots, its one 4000 mB fluid tank, its
//! Forge-Energy view and its own `buildcraftrobotics:robot_mj` view for package 27.
//!
//! Handlers never touch the per-tick table: they read and write the `buildcraftrobotics:robot`
//! attachment, so a host transaction rolls the write back, and mark the robot touched so the
//! next tick (or command) reloads the attachment into the table.

use mod_api::*;

use super::core::{robot_energy_to_micro_mj, CARGO_SLOTS, CARGO_STACK_LIMIT, FLUID_CAPACITY};
use super::entity::{self, RobotState};
use crate::energy::MjHandler;
use crate::mj::MICRO_PER_FE;

const MAX_FE: i64 = 1_000_000_000;

pub const ROBOT_MJ: EntityCapabilityKey<dyn MjHandler> =
    EntityCapabilityKey::new("buildcraftrobotics:robot_mj");

fn read(host: &mut dyn ServerHost, entity: EntityRef) -> RobotState {
    entity::read_state(host, entity)
}

fn write(host: &mut dyn ServerHost, entity: EntityRef, state: &RobotState) {
    entity::write_state(host, entity, state);
    entity::mark_touched(entity);
}

fn stack_limit(host: &dyn Host, stack: &ItemStack) -> u32 {
    host.max_stack_size(stack.item()).unwrap_or(CARGO_STACK_LIMIT).min(CARGO_STACK_LIMIT)
}

pub struct RobotItems {
    pub entity: EntityRef,
}

impl ResourceHandler<ItemResource> for RobotItems {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        CARGO_SLOTS
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<ItemResource> {
        let state = read(host, self.entity);
        state.cargo.get(index)?.as_ref().map(ItemResource::of)
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        let state = read(host, self.entity);
        state.cargo.get(index).and_then(|slot| slot.as_ref()).map_or(0, ItemStack::count)
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &ItemResource) -> u32 {
        if index >= CARGO_SLOTS {
            return 0;
        }
        stack_limit(host, resource.as_stack())
    }

    fn insert(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &ItemResource,
        amount: u32,
    ) -> u32 {
        if index >= CARGO_SLOTS || amount == 0 {
            return 0;
        }
        let mut state = read(host, self.entity);
        let limit = stack_limit(host, resource.as_stack());
        let slot = &mut state.cargo[index];
        let added = match slot {
            Some(existing) if existing.is_stackable_with(resource.as_stack()) => {
                let room = limit.saturating_sub(existing.count());
                let put = room.min(amount);
                if put > 0 {
                    let _ = existing.set_count(existing.count() + put);
                }
                put
            }
            Some(_) => 0,
            None => {
                let put = limit.min(amount);
                if put > 0 {
                    *slot = resource.to_stack(put);
                }
                put
            }
        };
        if added > 0 {
            write(host, self.entity, &state);
        }
        added
    }

    fn extract(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &ItemResource,
        amount: u32,
    ) -> u32 {
        if index >= CARGO_SLOTS || amount == 0 {
            return 0;
        }
        let mut state = read(host, self.entity);
        let Some(existing) = state.cargo[index].as_mut() else {
            return 0;
        };
        if !resource.matches(existing) {
            return 0;
        }
        let taken = existing.count().min(amount);
        if taken == 0 {
            return 0;
        }
        let left = existing.count() - taken;
        if left == 0 {
            state.cargo[index] = None;
        } else {
            let _ = existing.set_count(left);
        }
        write(host, self.entity, &state);
        taken
    }
}

pub struct RobotFluids {
    pub entity: EntityRef,
}

fn fluid_id(host: &dyn Host, resource: &FluidResource) -> Option<String> {
    let key = resource.fluid().key()?;
    Some(host.fluid_key_id(key))
}

impl ResourceHandler<FluidResource> for RobotFluids {
    fn size(&self, _host: &mut dyn ServerHost) -> usize {
        1
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        if index != 0 {
            return None;
        }
        let state = read(host, self.entity);
        let tank = state.fluid?;
        let key = host.fluid_key(&tank.fluid)?;
        let stack = FluidStack::new(key, tank.amount.max(1));
        Some(FluidResource::of(&stack))
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        if index != 0 {
            return 0;
        }
        read(host, self.entity).fluid.map_or(0, |tank| tank.amount)
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &FluidResource) -> u32 {
        if index != 0 {
            return 0;
        }
        let state = read(host, self.entity);
        match &state.fluid {
            None => FLUID_CAPACITY,
            Some(tank) => {
                if fluid_id(host, resource).as_deref() == Some(tank.fluid.as_str()) {
                    FLUID_CAPACITY
                } else {
                    0
                }
            }
        }
    }

    fn is_valid(&self, host: &mut dyn ServerHost, index: usize, resource: &FluidResource) -> bool {
        self.capacity(host, index, resource) > 0
    }

    fn insert(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &FluidResource,
        amount: u32,
    ) -> u32 {
        if index != 0 || amount == 0 {
            return 0;
        }
        let Some(id) = fluid_id(host, resource) else {
            return 0;
        };
        let mut state = read(host, self.entity);
        let put = match &mut state.fluid {
            Some(tank) if tank.fluid == id => {
                let room = FLUID_CAPACITY.saturating_sub(tank.amount);
                let put = room.min(amount);
                tank.amount += put;
                put
            }
            Some(_) => 0,
            None => {
                let put = FLUID_CAPACITY.min(amount);
                if put > 0 {
                    state.fluid = Some(entity::FluidStack { fluid: id, amount: put });
                }
                put
            }
        };
        if put > 0 {
            write(host, self.entity, &state);
        }
        put
    }

    fn extract(
        &self,
        host: &mut dyn ServerHost,
        _tx: &Transaction,
        index: usize,
        resource: &FluidResource,
        amount: u32,
    ) -> u32 {
        if index != 0 || amount == 0 {
            return 0;
        }
        let Some(id) = fluid_id(host, resource) else {
            return 0;
        };
        let mut state = read(host, self.entity);
        let Some(tank) = state.fluid.as_mut() else {
            return 0;
        };
        if tank.fluid != id {
            return 0;
        }
        let taken = tank.amount.min(amount);
        tank.amount -= taken;
        if tank.amount == 0 {
            state.fluid = None;
        }
        if taken > 0 {
            write(host, self.entity, &state);
        }
        taken
    }
}

pub struct RobotEnergy {
    pub entity: EntityRef,
}

fn to_fe(micro: i64) -> u32 {
    let fe = (micro.max(0) / MICRO_PER_FE).min(MAX_FE);
    u32::try_from(fe).unwrap_or(u32::MAX)
}

impl EnergyHandler for RobotEnergy {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        to_fe(robot_energy_to_micro_mj(read(host, self.entity).battery.stored))
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        to_fe(robot_energy_to_micro_mj(read(host, self.entity).battery.capacity))
    }

    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, amount: u32) -> u32 {
        if amount == 0 {
            return 0;
        }
        let micro = i64::from(amount).saturating_mul(MICRO_PER_FE);
        let mut state = read(host, self.entity);
        let remaining = state.battery.receive_power(micro, true);
        let accepted = (micro - remaining).max(0);
        if accepted > 0 {
            write(host, self.entity, &state);
        }
        u32::try_from(accepted / MICRO_PER_FE).unwrap_or(0).min(amount)
    }

    fn extract(&self, host: &mut dyn ServerHost, _tx: &Transaction, amount: u32) -> u32 {
        if amount == 0 {
            return 0;
        }
        let want_units = i64::from(amount).saturating_mul(MICRO_PER_FE / 10_000);
        let mut state = read(host, self.entity);
        let take = state.battery.stored.min(want_units);
        if take <= 0 {
            return 0;
        }
        state.battery.stored -= take;
        write(host, self.entity, &state);
        u32::try_from(take / (MICRO_PER_FE / 10_000)).unwrap_or(0).min(amount)
    }
}

pub struct RobotMj {
    pub entity: EntityRef,
}

impl MjHandler for RobotMj {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        robot_energy_to_micro_mj(read(host, self.entity).battery.stored)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> i64 {
        robot_energy_to_micro_mj(read(host, self.entity).battery.capacity)
    }

    fn insert(&self, host: &mut dyn ServerHost, _tx: &Transaction, micro: i64) -> i64 {
        if micro <= 0 {
            return 0;
        }
        let mut state = read(host, self.entity);
        let accepted = state.battery.accept_micro(micro, true);
        if accepted > 0 {
            write(host, self.entity, &state);
        }
        accepted
    }

    fn extract(&self, host: &mut dyn ServerHost, _tx: &Transaction, micro: i64) -> i64 {
        if micro <= 0 {
            return 0;
        }
        let units = micro / 10_000;
        if units <= 0 {
            return 0;
        }
        let mut state = read(host, self.entity);
        let take = state.battery.stored.min(units);
        if take <= 0 {
            return 0;
        }
        state.battery.stored -= take;
        write(host, self.entity, &state);
        take * 10_000
    }
}
