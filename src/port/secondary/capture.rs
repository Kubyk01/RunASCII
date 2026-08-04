use anyhow::Result;

pub trait Capture {
    fn capture_frame(&mut self) -> Result<Frame>;
}

#[derive(Clone)]
pub struct Frame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}
