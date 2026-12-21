//! The form every ECU application takes: one state struct and one step
//! function, called every 10 ms by the binary or by a host simulation.

use crate::time::Instant;

/// An ECU application. The binary's periodic task and the host simulation
/// run any application through this trait without knowing which one.
///
/// A new application is made at every wake or reset, so the latched faults
/// last until the next key cycle. The parameters are an argument of each
/// step and not of the constructor, so a parameter written while the unit
/// is awake takes effect at the next step without clearing the faults.
pub trait Application {
    /// The snapshot of everything the application reads in one step.
    type Inputs;
    /// Every output of the unit, complete on every step.
    type Outputs;
    /// The parameters, each checked against its bounds before a step gets
    /// them. `()` for an application without parameters.
    type Config;

    /// Runs one step at `now`. The step does not panic for any input.
    fn step(&mut self, now: Instant, inputs: &Self::Inputs, config: &Self::Config)
    -> Self::Outputs;
}
