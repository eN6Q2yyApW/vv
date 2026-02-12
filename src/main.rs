use log::debug;

mod app;
mod cli;
mod client;
mod config;
mod init;
mod model;
mod parser;
mod render;
mod store;
mod tools;
mod vv_schema;

fn main() {
    env_logger::init();
    debug!("debug log is on");
    if let Err(err) = app::run() {
        eprintln!("error: {:#}", err);
        std::process::exit(1);
    }
}
