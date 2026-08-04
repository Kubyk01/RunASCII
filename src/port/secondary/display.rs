use anyhow::Result;

pub trait Display {
    fn init(&mut self) -> Result<()>;
    fn update(&mut self, lines: &[String], changed_rows: &[bool]) -> Result<()>;
    fn flush(&mut self) -> Result<()>;
    fn reset(&mut self) -> Result<()>;
}
