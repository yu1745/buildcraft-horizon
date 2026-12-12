//! A fluid as the filters judge it (`FluidStack`), and BCCE's `FluidCompatRegistry`: which fluids
//! count as one. No Horizon type is named here; the 05 package's tanks and fluid handlers put
//! Horizon's fluids into a `FluidStack`.
//!
//! Only what a filter asks about is here: the fluid itself, the data components a fluid stack
//! carries and how much of it there is. `FluidCompatRegistry` also turns a stack into its
//! canonical fluid and lists every equivalent for a recipe; `canonical_of` is the first of
//! those, the rest belongs with the tanks.

/// What `FluidCompatRegistry.areEquivalent(Fluid, Fluid)` asks of a fluid.
pub trait Fluid: PartialEq {
    /// `Fluids.EMPTY`: the fluid that is nothing.
    fn is_empty(&self) -> bool;
    /// `Fluid.getFluidType()`: two fluids of one type are equivalent whatever their ids.
    fn same_type(&self, other: &Self) -> bool;
}

/// A fluid stack as the filters see it: the fluid, the data components it carries and how much
/// of it there is (`FluidStack.getFluid`, `getComponents`, `getAmount`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FluidStack<K, C> {
    pub fluid: K,
    pub components: C,
    pub amount: u64,
}

/// One group of `FluidCompatRegistry`: the fluids of a tag, the canonical fluid among them and
/// the ids that are members whatever the tag says.
pub struct FluidGroup<K> {
    tag: String,
    canonical: K,
    aliases: Vec<K>,
    in_tag: Box<dyn Fn(&K) -> bool>,
}

impl<K: PartialEq> FluidGroup<K> {
    /// `FluidGroup.matches`: the canonical fluid, an alias, or whatever the tag holds.
    pub fn matches(&self, fluid: &K) -> bool {
        *fluid == self.canonical || self.aliases.contains(fluid) || (self.in_tag)(fluid)
    }

    /// The tag the group was registered under; one tag is one group.
    pub fn tag(&self) -> &str {
        &self.tag
    }

    /// The fluid a tank of this group migrates to.
    pub fn canonical(&self) -> &K {
        &self.canonical
    }

    /// The ids that are members whatever the tag says.
    pub fn aliases(&self) -> &[K] {
        &self.aliases
    }
}

/// `FluidCompatRegistry`: the groups of fluids that count as one.
pub struct FluidCompat<K> {
    groups: Vec<FluidGroup<K>>,
}


impl<K: Fluid> FluidCompat<K> {
    /// A registry with no group in it: every fluid is equivalent to its own type alone.
    pub fn new() -> Self {
        Self { groups: Vec::new() }
    }

    /// `registerCanonical(tag, canonical, fallbackAliases...)`: the group of fluids `in_tag`
    /// holds, with the canonical fluid among them and the ids that are members whatever the tag
    /// says. Nothing is registered for an empty canonical fluid. Registering a tag again gives
    /// it the new canonical fluid and adds the aliases, as BCCE does.
    pub fn register(&mut self, tag: &str, canonical: K, aliases: Vec<K>, in_tag: impl Fn(&K) -> bool + 'static) {
        if canonical.is_empty() {
            return;
        }
        if let Some(group) = self.groups.iter_mut().find(|group| group.tag == tag) {
            group.canonical = canonical;
            group.aliases.extend(aliases);
            return;
        }
        self.groups.push(FluidGroup { tag: tag.to_owned(), canonical, aliases, in_tag: Box::new(in_tag) });
    }

    /// Every group, in registration order.
    pub fn groups(&self) -> &[FluidGroup<K>] {
        &self.groups
    }

    /// `areEquivalent(Fluid, Fluid)`: the same fluid, or one type of fluid, or two fluids of one
    /// group. An empty fluid is equivalent to an empty one alone.
    pub fn equivalent_fluids(&self, first: &K, second: &K) -> bool {
        if first == second {
            return true;
        }
        if first.same_type(second) {
            return true;
        }
        if first.is_empty() || second.is_empty() {
            return false;
        }
        self.groups.iter().any(|group| group.matches(first) && group.matches(second))
    }

    /// `areEquivalent(FluidStack, FluidStack)`: `null` is equivalent to `null` alone, an empty
    /// fluid to an empty one alone; otherwise the fluids must be equivalent and the components
    /// equal. The amount is not compared.
    pub fn equivalent<C: PartialEq>(&self, first: Option<&FluidStack<K, C>>, second: Option<&FluidStack<K, C>>) -> bool {
        let (Some(first), Some(second)) = (first, second) else {
            return first.is_none() && second.is_none();
        };
        if first.fluid.is_empty() || second.fluid.is_empty() {
            return first.fluid == second.fluid;
        }
        self.equivalent_fluids(&first.fluid, &second.fluid) && first.components == second.components
    }

    /// `canonicalize`: the canonical fluid of the group `fluid` is in, if it is in one.
    pub fn canonical_of(&self, fluid: &K) -> Option<&K> {
        self.groups.iter().find(|group| group.matches(fluid)).map(|group| &group.canonical)
    }
}

impl<K: Fluid> Default for FluidCompat<K> {
    fn default() -> Self {
        Self::new()
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    /// A fluid by its id, the type it belongs to and whether it is the empty one.
    #[derive(Clone, Debug, PartialEq, Eq)]
    struct TestFluid {
        id: u16,
        kind: u16,
        empty: bool,
    }

    impl Fluid for TestFluid {
        fn is_empty(&self) -> bool {
            self.empty
        }

        fn same_type(&self, other: &Self) -> bool {
            self.kind == other.kind
        }
    }

    fn fluid(id: u16) -> TestFluid {
        TestFluid { id, kind: id, empty: false }
    }

    fn typed(id: u16, kind: u16) -> TestFluid {
        TestFluid { id, kind, empty: false }
    }

    fn nothing() -> TestFluid {
        TestFluid { id: 0, kind: 0, empty: true }
    }

    fn stack(fluid: TestFluid, components: u32, amount: u64) -> FluidStack<TestFluid, u32> {
        FluidStack { fluid, components, amount }
    }

    #[test]
    fn the_same_fluid_the_same_type_or_one_group_are_equivalent() {
        let mut compat = FluidCompat::new();
        let (water, oil) = (fluid(1), fluid(2));
        assert!(compat.equivalent_fluids(&water, &water));
        assert!(!compat.equivalent_fluids(&water, &oil), "no group: another fluid is another fluid");
        // One type of fluid, whatever the ids.
        assert!(compat.equivalent_fluids(&water, &typed(9, 1)));
        assert!(!compat.equivalent_fluids(&water, &typed(9, 2)));
        // One group: the tag's fluids, the canonical one and the aliases.
        compat.register("c:water", water.clone(), vec![fluid(5)], |f| f.id == 7);
        assert!(compat.equivalent_fluids(&water, &fluid(7)), "the tag holds it");
        assert!(compat.equivalent_fluids(&fluid(7), &fluid(5)), "an alias is a member");
        assert!(compat.equivalent_fluids(&fluid(5), &water));
        assert!(!compat.equivalent_fluids(&water, &oil));
    }

    #[test]
    fn an_empty_fluid_is_equivalent_to_an_empty_one_alone() {
        let compat = FluidCompat::new();
        assert!(compat.equivalent_fluids(&nothing(), &nothing()));
        assert!(!compat.equivalent_fluids(&nothing(), &fluid(1)));
        assert!(!compat.equivalent_fluids(&fluid(1), &nothing()));
    }

    #[test]
    fn a_null_stack_is_equivalent_to_null_alone() {
        let compat = FluidCompat::new();
        let water = stack(fluid(1), 0, 1000);
        assert!(compat.equivalent::<u32>(None, None));
        assert!(!compat.equivalent(None, Some(&water)));
        assert!(!compat.equivalent(Some(&water), None));
    }

    #[test]
    fn two_stacks_are_equivalent_by_fluid_and_components_and_not_by_amount() {
        let compat = FluidCompat::new();
        let water = stack(fluid(1), 0, 1000);
        assert!(compat.equivalent(Some(&water), Some(&stack(fluid(1), 0, 5))));
        assert!(compat.equivalent(Some(&water), Some(&stack(typed(9, 1), 0, 5))), "one type of fluid");
        assert!(!compat.equivalent(Some(&water), Some(&stack(fluid(1), 7, 1000))), "another component");
        assert!(!compat.equivalent(Some(&water), Some(&stack(fluid(2), 0, 1000))));
        // An empty fluid in a stack: to an empty one alone, whatever the components.
        let empty = stack(nothing(), 3, 0);
        assert!(compat.equivalent(Some(&empty), Some(&stack(nothing(), 4, 9))));
        assert!(!compat.equivalent(Some(&empty), Some(&water)));
    }

    #[test]
    fn a_tag_registered_again_takes_the_new_canonical_fluid_and_adds_aliases() {
        let mut compat = FluidCompat::new();
        compat.register("c:water", fluid(1), vec![fluid(5)], |f| f.id == 7);
        compat.register("c:water", fluid(2), vec![fluid(6)], |f| f.id == 7);
        compat.register("c:oil", nothing(), vec![], |_| true);
        assert_eq!(compat.groups().len(), 1, "the same tag is one group, and an empty canonical fluid registers nothing");
        let group = &compat.groups()[0];
        assert_eq!(group.canonical(), &fluid(2));
        assert_eq!(group.aliases(), &[fluid(5), fluid(6)]);
        assert!(compat.equivalent_fluids(&fluid(7), &fluid(6)), "the tag's own test stays");
        assert_eq!(compat.canonical_of(&fluid(7)), Some(&fluid(2)));
        assert_eq!(compat.canonical_of(&fluid(3)), None);
    }
}
