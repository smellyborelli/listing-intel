//! Build cost stack and the offline checklist data.
//!
//! Both data files are embedded with [`include_str!`], so the binary carries
//! them and needs no runtime path or network.

pub mod cost_stack;

pub use cost_stack::{
    BuildCosts, BuildSource, BuildStack, Component, Contingency, CostLine, CostRange, OptionalLine,
    OptionalSite, SiteItem, Tier, TierLine, TierTable, VALID_TIERS, Wages, build_stack,
    build_stack_with, load_build_costs,
};
