#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;

const WEIGHT_R: u32 = 54;
const WEIGHT_G: u32 = 183;
const WEIGHT_B: u32 = 18;

pub fn luminance_bgra(pixels: &[u8], out: &mut [u8]) {
    debug_assert_eq!(pixels.len() % 4, 0);
    debug_assert_eq!(out.len(), pixels.len() / 4);

    #[cfg(target_arch = "x86_64")]
    {
        if is_x86_feature_detected!("sse2") {
            unsafe {
                luminance_sse2(pixels, out);
                return;
            }
        }
    }

    luminance_scalar(pixels, out);
}

fn luminance_scalar(pixels: &[u8], out: &mut [u8]) {
    for (i, o) in out.iter_mut().enumerate() {
        let idx = i * 4;
        let b = pixels[idx] as u32;
        let g = pixels[idx + 1] as u32;
        let r = pixels[idx + 2] as u32;
        *o = ((r * WEIGHT_R + g * WEIGHT_G + b * WEIGHT_B) >> 8) as u8;
    }
}

#[cfg(target_arch = "x86_64")]
unsafe fn luminance_sse2(pixels: &[u8], out: &mut [u8]) {
    let src = pixels.as_ptr();
    let dst = out.as_mut_ptr();
    let n = out.len();
    let mut i = 0;

    while i + 4 <= n {
        let a = _mm_loadu_si128(src.add(i * 4) as *const __m128i);
        let zero = _mm_setzero_si128();
        let lo = _mm_unpacklo_epi8(a, zero);
        let hi = _mm_unpackhi_epi8(a, zero);
        let weights = _mm_set_epi16(0, 54, 183, 18, 0, 54, 183, 18);
        let lo = _mm_madd_epi16(lo, weights);
        let hi = _mm_madd_epi16(hi, weights);
        let sum = _mm_hadd_epi32(lo, hi);
        let sum = _mm_srli_epi32(sum, 8);
        let packed = _mm_packs_epi32(sum, sum);
        let bytes = _mm_packus_epi16(packed, packed);
        _mm_storeu_si32(dst.add(i) as *mut u8, bytes);
        i += 4;
    }

    if i < n {
        luminance_scalar(&pixels[i * 4..], &mut out[i..]);
    }
}
