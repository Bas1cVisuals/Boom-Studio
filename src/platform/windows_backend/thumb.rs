use crate::config::WallpaperKind;
use crate::platform::thumb_cache_path;
use crate::platform::windows_backend::to_wide;
use anyhow::Result;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{ImageBuffer, Rgba};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use windows::core::{GUID, PCWSTR};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaType, IMFSourceReader, MFCreateAttributes, MFCreateMediaType,
    MFCreateSourceReaderFromURL, MFMediaType_Video, MFVideoFormat_NV12, MFVideoFormat_RGB32,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM,
};
use windows_core::PROPVARIANT;

const THUMB_W: u32 = 480;
const THUMB_H: u32 = 270;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn generate_thumbnail(source_path: &Path, kind: WallpaperKind) -> Option<PathBuf> {
    let out_path = thumb_cache_path(source_path)?;
    if out_path.exists() {
        return Some(out_path);
    }

    let res = match kind {
        WallpaperKind::Static => generate_image_thumb(source_path, &out_path)
            .or_else(|_| generate_ffmpeg_thumb(source_path, &out_path, false)),
        WallpaperKind::Video => generate_video_thumb_mf(source_path, &out_path, &MFVideoFormat_RGB32)
            .or_else(|_| generate_video_thumb_mf(source_path, &out_path, &MFVideoFormat_NV12))
            .or_else(|_| generate_ffmpeg_thumb(source_path, &out_path, true)),
    };

    if res.is_ok() && out_path.exists() {
        Some(out_path)
    } else {
        None
    }
}

fn save_jpeg_thumb(img: image::DynamicImage, dst: &Path) -> Result<()> {
    let resized = img.resize_to_fill(THUMB_W, THUMB_H, FilterType::Triangle);
    let rgb = resized.to_rgb8();
    let tmp = dst.with_extension("jpg.tmp");
    {
        let mut file = std::fs::File::create(&tmp)?;
        let mut enc = JpegEncoder::new_with_quality(&mut file, 85);
        enc.encode_image(&rgb)?;
    }
    if dst.exists() {
        let _ = std::fs::remove_file(dst);
    }
    std::fs::rename(&tmp, dst)?;
    Ok(())
}

fn generate_image_thumb(src: &Path, dst: &Path) -> Result<()> {
    let img = image::open(src)?;
    save_jpeg_thumb(img, dst)
}

fn create_mf_reader_with_wide_codecs(src: &Path) -> Result<IMFSourceReader> {
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 2)?;
        if let Some(ref a) = attrs {
            // Unlocks built-in/installed MFT color conversion & HW decoding (HEVC, VP9, AV1, 10-bit, etc.)
            let _ = a.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
            let _ = a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
        }
        let wide = to_wide(&src.to_string_lossy());
        let reader = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), attrs.as_ref())?;
        Ok(reader)
    }
}

fn generate_video_thumb_mf(src: &Path, dst: &Path, subtype: &GUID) -> Result<()> {
    unsafe {
        let reader = create_mf_reader_with_wide_codecs(src)?;

        let out_type: IMFMediaType = MFCreateMediaType()?;
        out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        out_type.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        reader.SetCurrentMediaType(
            MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
            None,
            &out_type,
        )?;

        // Try 1.0s first (avoids black intro frames), then fall back to 0.0s for very short clips.
        for seek_hns in [10_000_000i64, 0i64] {
            let pos = PROPVARIANT::from(seek_hns);
            let _ = reader.SetCurrentPosition(&GUID::zeroed(), &pos);

            let actual_type =
                reader.GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)?;
            let packed = actual_type.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let width = (packed >> 32) as u32;
            let height = (packed & 0xFFFF_FFFF) as u32;
            if width == 0 || height == 0 {
                anyhow::bail!("Invalid video frame dimensions");
            }

            let default_stride = if *subtype == MFVideoFormat_RGB32 {
                width * 4
            } else {
                width
            };
            let stride_raw = actual_type
                .GetUINT32(&MF_MT_DEFAULT_STRIDE)
                .unwrap_or(default_stride) as i32;
            let top_down = stride_raw >= 0;
            let abs_stride = stride_raw.unsigned_abs() as usize;

            for _ in 0..24 {
                let mut flags = 0u32;
                let mut sample = None;
                reader.ReadSample(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    0,
                    None,
                    Some(&mut flags),
                    None,
                    Some(&mut sample),
                )?;

                if let Some(sample) = sample {
                    let buffer = sample.ConvertToContiguousBuffer()?;
                    let mut ptr = std::ptr::null_mut();
                    let mut cur_len = 0u32;
                    buffer.Lock(&mut ptr, None, Some(&mut cur_len))?;

                    let slice = std::slice::from_raw_parts(ptr, cur_len as usize);
                    let rgba_opt = if *subtype == MFVideoFormat_RGB32 {
                        Some(rgb32_to_rgba(slice, width, height, abs_stride, top_down))
                    } else if *subtype == MFVideoFormat_NV12 {
                        nv12_to_rgba(slice, width, height, abs_stride)
                    } else {
                        None
                    };

                    let _ = buffer.Unlock();

                    if let Some(rgba) = rgba_opt {
                        if let Some(img) = ImageBuffer::<Rgba<u8>, _>::from_raw(width, height, rgba)
                        {
                            return save_jpeg_thumb(image::DynamicImage::ImageRgba8(img), dst);
                        }
                    }
                }
            }
        }
    }

    anyhow::bail!("No video frame read for thumbnail")
}

fn rgb32_to_rgba(
    slice: &[u8],
    width: u32,
    height: u32,
    abs_stride: usize,
    top_down: bool,
) -> Vec<u8> {
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let row_bytes = (width * 4) as usize;
    let stride = abs_stride.max(row_bytes);

    for y in 0..height as usize {
        let src_y = if top_down {
            y
        } else {
            (height as usize - 1) - y
        };
        let src_off = src_y * stride;
        if src_off + row_bytes > slice.len() {
            break;
        }
        let src_row = &slice[src_off..src_off + row_bytes];
        let dst_row = &mut rgba[y * row_bytes..(y + 1) * row_bytes];
        for (s, d) in src_row
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
        {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = 255;
        }
    }
    rgba
}

fn nv12_to_rgba(slice: &[u8], width: u32, height: u32, abs_stride: usize) -> Option<Vec<u8>> {
    let w = width as usize;
    let h = height as usize;
    let stride = abs_stride.max(w);
    let y_plane_size = stride.checked_mul(h)?;
    let uv_rows = h.div_ceil(2);
    let required = y_plane_size.checked_add(stride.checked_mul(uv_rows)?)?;
    if slice.len() < required {
        return None;
    }

    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        let y_row = y * stride;
        let uv_row = y_plane_size + (y / 2) * stride;
        for x in 0..w {
            let luma = slice[y_row + x] as f32;
            let uv_idx = uv_row + (x & !1);
            let u = slice[uv_idx] as f32 - 128.0;
            let v = slice[uv_idx + 1] as f32 - 128.0;

            let r = (luma + 1.402 * v).clamp(0.0, 255.0) as u8;
            let g = (luma - 0.344136 * u - 0.714136 * v).clamp(0.0, 255.0) as u8;
            let b = (luma + 1.772 * u).clamp(0.0, 255.0) as u8;

            let dst = (y * w + x) * 4;
            rgba[dst] = r;
            rgba[dst + 1] = g;
            rgba[dst + 2] = b;
            rgba[dst + 3] = 255;
        }
    }
    Some(rgba)
}

/// Optional wide-compatibility fallback using system `ffmpeg` on PATH (never bundled).
/// Handles MKV, ProRes, 10-bit HEVC/VP9/AV1, FLV, exotic AVI, animated WebP/GIF, etc.
fn generate_ffmpeg_thumb(src: &Path, dst: &Path, is_video: bool) -> Result<()> {
    let tmp = dst.with_extension("jpg.tmp");
    let vf = format!(
        "scale={THUMB_W}:{THUMB_H}:force_original_aspect_ratio=increase,crop={THUMB_W}:{THUMB_H}"
    );
    let seek_candidates: &[&str] = if is_video { &["00:00:01", "00:00:00"] } else { &["00:00:00"] };

    for seek in seek_candidates {
        let mut cmd = Command::new("ffmpeg");
        cmd.creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .arg("-hide_banner")
            .arg("-loglevel")
            .arg("error")
            .arg("-y");
        if is_video {
            cmd.arg("-ss").arg(seek);
        }
        cmd.arg("-i")
            .arg(src)
            .arg("-frames:v")
            .arg("1")
            .arg("-vf")
            .arg(&vf)
            .arg("-q:v")
            .arg("3")
            .arg(&tmp);

        let ok = cmd
            .status()
            .map(|s| s.success() && tmp.exists() && std::fs::metadata(&tmp).map(|m| m.len() > 0).unwrap_or(false))
            .unwrap_or(false);

        if ok {
            if dst.exists() {
                let _ = std::fs::remove_file(dst);
            }
            std::fs::rename(&tmp, dst)?;
            return Ok(());
        }
    }

    let _ = std::fs::remove_file(&tmp);
    anyhow::bail!("ffmpeg fallback unavailable or failed to extract frame")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nv12_to_rgba_converts_neutral_frame_with_padding_stride() {
        let w = 4u32;
        let h = 2u32;
        let stride = 8usize;
        // Neutral gray Y=128, U=128, V=128
        let mut buf = vec![128u8; stride * (h as usize + 1)];
        let rgba = nv12_to_rgba(&buf, w, h, stride).expect("valid nv12 buffer");
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert_eq!(&rgba[0..4], &[128, 128, 128, 255]);

        // Too-short buffer must be rejected safely instead of panicking
        buf.truncate(4);
        assert!(nv12_to_rgba(&buf, w, h, stride).is_none());
    }

    #[test]
    fn save_jpeg_thumb_writes_expected_dimensions_atomically() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("boom_thumb_test_{now}"));
        std::fs::create_dir_all(&dir).unwrap();
        let dst = dir.join("preview.jpg");
        let img = image::DynamicImage::ImageRgba8(ImageBuffer::from_pixel(
            640,
            360,
            Rgba([40, 80, 120, 255]),
        ));

        save_jpeg_thumb(img, &dst).unwrap();
        assert!(dst.exists());
        assert!(!dst.with_extension("jpg.tmp").exists());

        let decoded = image::open(&dst).unwrap();
        assert_eq!(decoded.width(), THUMB_W);
        assert_eq!(decoded.height(), THUMB_H);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
