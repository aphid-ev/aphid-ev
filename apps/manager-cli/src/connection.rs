//! What a command talks to.

use clap::Args;
use manager_core::session::Session;
use manager_core::simulation::Simulation;

use crate::output::Failure;

#[derive(Args)]
pub struct Connection {
    /// Use a simulated car in place of the CAN/USB interface. Every run starts
    /// with the same car.
    #[arg(long, global = true)]
    simulate: bool,
}

impl Connection {
    pub fn is_simulated(&self) -> bool {
        self.simulate
    }

    /// Names the car in a question, when it is not the real one.
    pub fn car(&self) -> &'static str {
        if self.simulate {
            " of the simulated car"
        } else {
            ""
        }
    }

    /// Connects, or fails at once. It does not wait for an interface.
    pub async fn open(&self) -> Result<Session, Failure> {
        let session = if self.simulate {
            Session::simulate(&Simulation::default()).await
        } else {
            Session::connect().await
        };
        Ok(session?)
    }
}
