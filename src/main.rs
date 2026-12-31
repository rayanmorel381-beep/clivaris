use clivaris::api::VERSION;
use clivaris::runtime::config;
use clivaris::services::ai::session;
use clivaris::terminal::input;
use clivaris::workspace::permissions;
use std::process::ExitCode;

mod application;
mod commands;
mod runtime {
    pub(crate) mod platform;
}
mod services {
    pub(crate) mod ai {
        pub(crate) mod agent;
        pub(crate) mod application;
        pub(crate) mod live;
        pub(crate) mod presentation;
    }
    pub(crate) mod transport;
}
mod terminal;
mod workspace {
    pub(crate) mod patch;
    pub(crate) mod preview;
    pub(crate) mod tools;
}

use clivaris::runtime::params;
use clivaris::runtime::telemetry;
use runtime::platform;
use services::{ai::agent, transport::remote};
use terminal::{screen, ui};
use workspace::{patch, preview, tools};

fn main() -> ExitCode {
    match application::start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
