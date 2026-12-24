#![windows_subsystem = "windows"]

mod audio;
mod gigaam;
mod input;
mod settings;
mod speech;
mod ui;

fn main() {
    ui::run();
}
