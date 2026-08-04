pub struct Config {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub ascii_chars: Vec<char>,
    pub capture_window: Option<String>,
    pub force_x11: bool,
    pub sync: bool,
}
