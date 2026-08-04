use crate::port::secondary::display::Display;
use anyhow::Result;
use crossterm::{cursor, terminal, ExecutableCommand};
use std::io::{stdout, Write};

pub struct TerminalDisplay;

impl TerminalDisplay {
    pub fn new() -> Self {
        Self
    }
}

impl Display for TerminalDisplay {
    fn init(&mut self) -> Result<()> {
        terminal::enable_raw_mode()?;
        let mut stdout = stdout();
        stdout.execute(terminal::EnterAlternateScreen)?;
        stdout.execute(terminal::Clear(terminal::ClearType::All))?;
        Ok(())
    }

    fn update(&mut self, lines: &[String], changed_rows: &[bool]) -> Result<()> {
        let mut stdout = stdout();
        for (i, &changed) in changed_rows.iter().enumerate() {
            if changed {
                let line = lines.get(i).map(|s| s.as_str()).unwrap_or("");
                stdout.execute(cursor::MoveTo(0, i as u16))?;
                stdout.write_all(line.as_bytes())?;
                stdout.execute(terminal::Clear(terminal::ClearType::UntilNewLine))?;
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        stdout().flush()?;
        Ok(())
    }

    fn reset(&mut self) -> Result<()> {
        stdout().execute(terminal::LeaveAlternateScreen)?;
        terminal::disable_raw_mode()?;
        Ok(())
    }
}
