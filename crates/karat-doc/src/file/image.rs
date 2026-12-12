//! `utils/image.py` dengan crate `image` (U5 a, DEV-35): `strip_exif_data` (27-49). Byte keluaran encoder berbeda
//! dari PIL, sehingga `content_hash` dan `file_size` berkas yang diproses ikut berbeda (DEV-35).

use image::ImageDecoder;
use karat_core::{ExcType, FrappeError, FrappeResult};

/// `strip_exif_data(content, "image/jpeg")`: tanpa EXIF dikembalikan apa adanya; selain itu orientasi EXIF
/// diterapkan ke piksel lalu disimpan ulang tanpa EXIF (kualitas bawaan PIL 75).
pub fn strip_exif_data(content: &[u8]) -> FrappeResult<Vec<u8>> {
    let mut decoder = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(content))
        .map_err(|e| unidentified(&e))?;
    let has_exif = decoder
        .exif_metadata()
        .map_err(|e| unidentified(&e))?
        .is_some_and(|x| !x.is_empty());
    if !has_exif {
        return Ok(content.to_vec());
    }
    let orientation = decoder.orientation().map_err(|e| unidentified(&e))?;
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(|e| unidentified(&e))?;
    img.apply_orientation(orientation);
    let rgb = match img {
        image::DynamicImage::ImageRgb8(_) | image::DynamicImage::ImageLuma8(_) => img,
        other => image::DynamicImage::ImageRgb8(other.to_rgb8()),
    };
    let mut out = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 75);
    rgb.write_with_encoder(enc).map_err(|e| unidentified(&e))?;
    Ok(out)
}

/// `PIL.UnidentifiedImageError` untuk isi yang tidak bisa dibaca.
fn unidentified(e: &dyn std::fmt::Display) -> FrappeError {
    FrappeError::new(
        ExcType::OSError,
        format!("cannot identify image file ({e})"),
    )
}

/// `optimize_image(content, content_type, max_width, max_height)` (52-84): `thumbnail` (LANCZOS, rasio
/// dipertahankan, tidak diperbesar) ke `max(min(max, sisi * 0.8), 200)`, simpan ulang (JPEG kualitas 85); hasil
/// dipakai hanya bila lebih kecil. Gagal = `Err(pesan)` untuk `msgprint("Failed to optimize image: ...")` dan isi
/// asli dipakai. EXIF tidak disalin (DEV-35); GIF animasi hanya frame pertama (DEV-35).
pub fn optimize_image(
    content: &[u8],
    content_type: &str,
    max_width: f64,
    max_height: f64,
) -> Result<Vec<u8>, String> {
    if content_type == "image/svg+xml" {
        return Ok(content.to_vec());
    }
    let format = match content_type {
        "image/jpeg" => image::ImageFormat::Jpeg,
        "image/png" => image::ImageFormat::Png,
        "image/gif" => image::ImageFormat::Gif,
        "image/webp" => image::ImageFormat::WebP,
        other => {
            let sub = other.split('/').nth(1).unwrap_or("").to_uppercase();
            return Err(format!("'{sub}'"));
        }
    };
    let img = image::load_from_memory(content)
        .map_err(|e| format!("cannot identify image file ({e})"))?;
    let (w, h) = (f64::from(img.width()), f64::from(img.height()));
    let mh = (max_height.min(h * 0.8)).max(200.0);
    let mw = (max_width.min(w * 0.8)).max(200.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let img = if w > mw || h > mh {
        img.resize(mw as u32, mh as u32, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    let mut out = Vec::new();
    match format {
        image::ImageFormat::Jpeg => {
            let rgb = image::DynamicImage::ImageRgb8(img.to_rgb8());
            let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
            rgb.write_with_encoder(enc).map_err(|e| e.to_string())?;
        }
        f => img
            .write_to(&mut std::io::Cursor::new(&mut out), f)
            .map_err(|e| e.to_string())?,
    }
    Ok(if out.len() < content.len() {
        out
    } else {
        content.to_vec()
    })
}
