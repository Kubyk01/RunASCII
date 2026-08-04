use crate::util::simd::luminance_bgra;
use rayon::prelude::*;

pub struct AsciiConverter {
    chars: Vec<char>,
    max_luminance: u8,
}

impl AsciiConverter {
    pub fn new(chars: Vec<char>) -> Self {
        let max_luminance = 255;
        Self { chars, max_luminance }
    }

    pub fn convert(&self, pixels: &[u8], src_width: u32, src_height: u32,
                   out_cols: u32, out_rows: u32) -> Vec<String> {
        let pixel_count = (src_width * src_height) as usize;
        let mut luminance = vec![0u8; pixel_count];
        luminance_bgra(pixels, &mut luminance);

        let scale_x = src_width as f32 / out_cols as f32;
        let scale_y = src_height as f32 / out_rows as f32;
        let chars = &self.chars;
        let max_lum = self.max_luminance;

        (0..out_rows)
            .into_par_iter()
            .map(|row| {
                let y_start = (row as f32 * scale_y) as u32;
                let y_end = ((row as f32 + 1.0) * scale_y).min(src_height as f32) as u32;
                let mut line = String::with_capacity(out_cols as usize);
                for col in 0..out_cols {
                    let x_start = (col as f32 * scale_x) as u32;
                    let x_end = ((col as f32 + 1.0) * scale_x).min(src_width as f32) as u32;
                    let mut sum = 0u64;
                    let mut count = 0u64;
                    for y in y_start..y_end {
                        for x in x_start..x_end {
                            sum += luminance[(y * src_width + x) as usize] as u64;
                            count += 1;
                        }
                    }
                    let avg_lum = if count > 0 { (sum / count) as u8 } else { 0 };
                    let char_idx = ((avg_lum as usize) * (chars.len() - 1)) / (max_lum as usize);
                    let ch = chars.get(char_idx).unwrap_or(&' ');
                    line.push(*ch);
                }
                line
            })
            .collect()
    }
}
