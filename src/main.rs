mod adapter;
mod application;
mod configuration;
mod port;
mod util;

use adapter::driving::cli::CliAdapter;
use port::primary::application::Application;
use anyhow::Result;
use crossterm::terminal::size;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

fn main() -> Result<()> {
    let running = Arc::new(AtomicBool::new(true));
    let r = running.clone();
    ctrlc::set_handler(move || {
        r.store(false, Ordering::SeqCst);
    })?;

    let (term_width, term_height) = size()?;
    let mut app = CliAdapter::new(term_width as u32, term_height as u32);
    app.set_running_flag(running);
    app.run()?;
    Ok(())
}
