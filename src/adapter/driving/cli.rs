use clap::Parser;
use crate::port::primary::application::Application;
use crate::adapter::secondary::capture::create_capture;
use crate::adapter::secondary::display::TerminalDisplay;
use crate::application::service::Service;
use crate::configuration::config::Config;
use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::process::{Command, Child};
use std::time::Duration;
use std::thread;

#[derive(Parser, Debug)]
pub struct Args {
    pub app_name: Option<String>,
    #[arg(short = 'W', long = "width")]
    pub width: Option<u32>,
    #[arg(short = 'H', long = "height")]
    pub height: Option<u32>,
    #[arg(short = 'F', long = "fps", default_value = "30")]
    pub fps: u32,
    #[arg(short = 'c', long = "chars", default_value = "@%#*+=-:. ")]
    pub chars: String,
    #[arg(long = "x11")]
    pub force_x11: bool,
    #[arg(long = "sync", default_value = "true")]
    pub sync: bool,
}

pub struct CliAdapter {
    term_width: u32,
    term_height: u32,
    running: Option<Arc<AtomicBool>>,
}

impl CliAdapter {
    pub fn new(term_width: u32, term_height: u32) -> Self {
        Self { term_width, term_height, running: None }
    }

    pub fn set_running_flag(&mut self, flag: Arc<AtomicBool>) {
        self.running = Some(flag);
    }

    fn check_tools() -> Result<()> {
        for tool in &["xdotool", "wmctrl"] {
            if Command::new("which").arg(tool).output().is_err() {
                anyhow::bail!(
                    "{} not found. Please install it (e.g., sudo apt install {})",
                    tool, tool
                );
            }
        }
        Ok(())
    }
}

impl Application for CliAdapter {
    fn run(&mut self) -> Result<()> {
        let args = Args::parse();

        if args.sync {
            Self::check_tools()?;
        }

        let mut app_child: Option<Child> = None;
        if let Some(app) = &args.app_name {
            let child = Command::new(app)
                .spawn()
                .expect("Failed to start application");
            app_child = Some(child);
            thread::sleep(Duration::from_secs(2));
        }

        let width = args.width.unwrap_or(self.term_width);
        let height = args.height.unwrap_or(self.term_height);

        let config = Config {
            width,
            height,
            fps: args.fps,
            ascii_chars: args.chars.chars().collect(),
            capture_window: args.app_name.clone(),
            force_x11: args.force_x11 || cfg!(not(target_os = "linux")) || std::env::var("XDG_SESSION_TYPE").unwrap_or_default() != "wayland",
            sync: args.sync,
        };

        let sync_handle = if config.sync && app_child.is_some() {
            let app_name = args.app_name.clone().unwrap_or_default();
            let running = self.running.clone();
            Some(thread::spawn(move || {
                sync_windows(&app_name, running);
            }))
        } else {
            None
        };

        let capture = create_capture(&config)?;
        let display = Box::new(TerminalDisplay::new());

        let mut service = Service::new(capture, display, config);
        if let Some(flag) = &self.running {
            service.set_running_flag(flag.clone());
        }
        let result = service.run();

        if let Some(handle) = sync_handle {
            let _ = handle.join();
        }

        if let Some(mut child) = app_child {
            let _ = child.kill();
        }

        result
    }
}

fn sync_windows(app_name: &str, running: Option<Arc<AtomicBool>>) {
    let get_window_id = |name: &str| -> Option<String> {
        let output = Command::new("xdotool")
            .args(["search", "--name", name])
            .output()
            .ok()?;
        if output.status.success() {
            let ids = String::from_utf8_lossy(&output.stdout);
            ids.lines().next().map(|s| s.to_string())
        } else {
            None
        }
    };

    let app_win = loop {
        if let Some(flag) = &running {
            if !flag.load(Ordering::SeqCst) {
                return;
            }
        }
        if let Some(id) = get_window_id(app_name) {
            break id;
        }
        thread::sleep(Duration::from_millis(200));
    };

    let term_win = {
        let output = Command::new("xdotool").args(["getactivewindow"]).output().ok();
        let id = output
            .map(|o| {
                if o.status.success() {
                    String::from_utf8_lossy(&o.stdout).trim().to_string()
                } else {
                    String::new()
                }
            })
            .unwrap_or_default();
        if id.is_empty() {
            eprintln!("Could not get terminal window ID. Skipping sync.");
            return;
        }
        let _ = Command::new("xdotool")
            .args(["set_window", "--name", "RunASCII-Terminal", &id])
            .output();
        id
    };

    let _ = Command::new("wmctrl")
        .args(["-r", "RunASCII-Terminal", "-b", "add,above"])
        .output();

    loop {
        if let Some(flag) = &running {
            if !flag.load(Ordering::SeqCst) {
                break;
            }
        }

        let app_geom = {
            let output = Command::new("xdotool")
                .args(["getwindowgeometry", "--shell", &app_win])
                .output()
                .ok();
            if let Some(out) = output {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout);
                    let mut x = 0; let mut y = 0; let mut w = 0; let mut h = 0;
                    for line in s.lines() {
                        if line.starts_with("WINDOW_X=") { x = line[9..].trim().parse().unwrap_or(0); }
                        else if line.starts_with("WINDOW_Y=") { y = line[9..].trim().parse().unwrap_or(0); }
                        else if line.starts_with("WIDTH=") { w = line[6..].trim().parse().unwrap_or(0); }
                        else if line.starts_with("HEIGHT=") { h = line[7..].trim().parse().unwrap_or(0); }
                    }
                    Some((x, y, w, h))
                } else { None }
            } else { None }
        };

        if let Some((ax, ay, aw, ah)) = app_geom {
            let term_geom = {
                let output = Command::new("xdotool")
                    .args(["getwindowgeometry", "--shell", &term_win])
                    .output()
                    .ok();
                if let Some(out) = output {
                    if out.status.success() {
                        let s = String::from_utf8_lossy(&out.stdout);
                        let mut x = 0; let mut y = 0; let mut w = 0; let mut h = 0;
                        for line in s.lines() {
                            if line.starts_with("WINDOW_X=") { x = line[9..].trim().parse().unwrap_or(0); }
                            else if line.starts_with("WINDOW_Y=") { y = line[9..].trim().parse().unwrap_or(0); }
                            else if line.starts_with("WIDTH=") { w = line[6..].trim().parse().unwrap_or(0); }
                            else if line.starts_with("HEIGHT=") { h = line[7..].trim().parse().unwrap_or(0); }
                        }
                        Some((x, y, w, h))
                    } else { None }
                } else { None }
            };

            if let Some((tx, ty, tw, th)) = term_geom {
                if tw != aw || th != ah {
                    let _ = Command::new("xdotool")
                        .args(["windowsize", &app_win, &tw.to_string(), &th.to_string()])
                        .output();
                }
                if tx != ax || ty != ay {
                    let _ = Command::new("xdotool")
                        .args(["windowmove", &app_win, &tx.to_string(), &ty.to_string()])
                        .output();
                }
                let _ = Command::new("wmctrl")
                    .args(["-r", "RunASCII-Terminal", "-b", "add,above"])
                    .output();
            }
        }

        thread::sleep(Duration::from_millis(200));
    }
}
