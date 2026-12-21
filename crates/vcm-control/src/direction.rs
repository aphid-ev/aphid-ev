/// The two switches of the gear lever, as read this tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DirectionSwitches {
    pub forward: bool,
    pub reverse: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum DirectionInput {
    Forward,
    Reverse,
    Contradicting,
}

impl DirectionSwitches {
    /// The direction the switches ask for, or `None` with neither closed.
    pub fn direction(&self) -> Option<DirectionInput> {
        match (self.forward, self.reverse) {
            (false, false) => None,
            (true, false) => Some(DirectionInput::Forward),
            (false, true) => Some(DirectionInput::Reverse),
            (true, true) => Some(DirectionInput::Contradicting),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum DirectionError {
    Overspeed,
    InconsistentInput,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Direction {
    Forward,
    #[default]
    Neutral,
    Reverse,
    Error,
}

#[derive(Debug, Default)]
pub struct DirectionController {
    current: Direction,
}

impl DirectionController {
    const MAX_SHIFTING_SPEED: f32 = 3.0; // m/s

    pub fn current(&self) -> Direction {
        self.current
    }

    pub fn tick(
        &mut self,
        speed: f32,
        input: DirectionSwitches,
    ) -> Result<Direction, DirectionError> {
        if let Some(input) = input.direction() {
            if speed > Self::MAX_SHIFTING_SPEED {
                return Err(DirectionError::Overspeed);
            }

            self.current = match input {
                DirectionInput::Forward => Direction::Forward,
                DirectionInput::Reverse => Direction::Reverse,
                DirectionInput::Contradicting => return Err(DirectionError::InconsistentInput),
            }
        }

        Ok(self.current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(forward: bool, reverse: bool) -> DirectionSwitches {
        DirectionSwitches { forward, reverse }
    }

    #[test]
    fn direction_follows_the_switches() {
        let direction = |forward, reverse| inputs(forward, reverse).direction();

        assert_eq!(direction(false, false), None);
        assert_eq!(direction(true, false), Some(DirectionInput::Forward));
        assert_eq!(direction(false, true), Some(DirectionInput::Reverse));
        assert_eq!(direction(true, true), Some(DirectionInput::Contradicting));
    }

    #[test]
    fn starts_in_neutral_and_holds_without_input() {
        let mut controller = DirectionController::default();

        assert_eq!(
            controller.tick(0.0, inputs(false, false)),
            Ok(Direction::Neutral)
        );
    }

    #[test]
    fn shifts_below_the_speed_limit() {
        let mut controller = DirectionController::default();

        assert_eq!(
            controller.tick(1.0, inputs(true, false)),
            Ok(Direction::Forward)
        );
        assert_eq!(
            controller.tick(0.0, inputs(false, false)),
            Ok(Direction::Forward)
        );
        assert_eq!(
            controller.tick(0.0, inputs(false, true)),
            Ok(Direction::Reverse)
        );
    }

    #[test]
    fn refuses_to_shift_at_speed() {
        let mut controller = DirectionController::default();

        assert_eq!(
            controller.tick(3.5, inputs(false, true)),
            Err(DirectionError::Overspeed)
        );
        assert_eq!(controller.current(), Direction::Neutral);
    }

    #[test]
    fn refuses_contradicting_inputs() {
        let mut controller = DirectionController::default();

        assert_eq!(
            controller.tick(0.0, inputs(true, true)),
            Err(DirectionError::InconsistentInput)
        );
        assert_eq!(controller.current(), Direction::Neutral);
    }
}
