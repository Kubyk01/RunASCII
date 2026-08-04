use crate::port::secondary::capture::Capture;
use crate::port::secondary::display::Display;
use crate::util::ascii::AsciiConverter;
use crate::configuration::config::Config;
use std::time::{Duration, Instant};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use anyhow::Result;
use crossterm::terminal::size;

pub struct Service {
    capture: Box<dyn Capture>,
    display: Box<dyn Display>,
    converter: AsciiConverter,
    config: Config,
    running: Option<Arc<AtomicBool>>,
}

impl Service {
    pub fn new(capture: Box<dyn Capture>, display: Box<dyn Display>, config: Config) -> Self {
        let converter = AsciiConverter::new(config.ascii_chars.clone());
        Self { capture, display, converter, config, running: None }
    }

    pub fn set_running_flag(&mut self, flag: Arc<AtomicBool>) {
        self.running = Some(flag);
    }

    pub fn run(&mut self) -> Result<()> {
        self.display.init()?;
        let result = self.run_loop();
        let _ = self.display.reset();
        result
    }

    fn run_loop(&mut self) -> Result<()> {
        let frame_interval = Duration::from_secs_f32(1.0 / self.config.fps as f32);
        let mut last_frame_time = Instant::now();
        let mut previous_ascii_lines: Vec<String> = Vec::new();
        let mut last_term_size = (self.config.width, self.config.height);
        let resize_check_interval = Duration::from_millis(100);

        loop {
            if let Some(flag) = &self.running {
                if !flag.load(Ordering::SeqCst) {
                    break;
                }
            }

            if last_frame_time.elapsed() >= resize_check_interval || last_frame_time.elapsed().as_millis() == 0 {
                if let Ok((w, h)) = size() {
                    let (w, h) = (w as u32, h as u32);
                    if w != last_term_size.0 || h != last_term_size.1 {
                        self.config.width = w;
                        self.config.height = h;
                        last_term_size = (w, h);
                        previous_ascii_lines.clear();
                    }
                }
            }

            let frame = self.capture.capture_frame()?;
            let (cols, rows) = (self.config.width, self.config.height);
            let ascii_lines = self.converter.convert(&frame.data, frame.width, frame.height, cols, rows);

            let mut changed_rows = Vec::with_capacity(rows as usize);
            if previous_ascii_lines.is_empty() {
                changed_rows.resize(rows as usize, true);
            } else {
                for (new, old) in ascii_lines.iter().zip(previous_ascii_lines.iter()) {
                    changed_rows.push(new != old);
                }
            }

            self.display.update(&ascii_lines, &changed_rows)?;
            self.display.flush()?;
            previous_ascii_lines = ascii_lines;

            let elapsed = last_frame_time.elapsed();
            if elapsed < frame_interval {
                std::thread::sleep(frame_interval - elapsed);
            }
            last_frame_time = Instant::now();
        }
        Ok(())
    }
}
