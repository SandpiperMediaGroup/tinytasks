// No console window for the release app (stdio still works when an agent launches `tinytasks mcp`).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent_stickies;
mod app;
mod appicon;
mod arrange;
mod corner;
mod assistants;
mod clipboard;
mod fsutil;
mod layers;
mod merge;
mod stacks;
mod starcard;
mod startup;
mod stickies;
mod store;
mod agent_state;
mod questions;
mod desk;
mod launch;
mod mcp;
mod menu;
mod notify;
mod otherapps;
mod selfupdate;
mod trayicon;
mod traypreview;
mod updates;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("mcp") => mcp::run(),
        _ => app::run(args.iter().any(|a| a == "--background") || launch::quiet_requested()),
    }
}
