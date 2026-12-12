//! `utils/image.py` dengan crate `image` (U5 a, DEV-35): `strip_exif_data` (27-49). Byte keluaran encoder berbeda
//! dari PIL, sehingga `content_hash` dan `file_size` berkas yang diproses ikut berbeda (DEV-35).

use image::ImageDecoder;
use karat_core::{ExcType, FrappeError, FrappeResult};

/// `PIL.Image.MAX_IMAGE_PIXELS` (`int(1024 * 1024 * 1024 // 4 // 3)`).
const MAX_IMAGE_PIXELS: u64 = 1024 * 1024 * 1024 / 4 / 3;

/// `Image._decompression_bomb_check(size)` yang dijalankan `Image.open`: `DecompressionBombError` bila jumlah piksel
/// header melebihi `2 * MAX_IMAGE_PIXELS` (178.956.970); di atas `MAX_IMAGE_PIXELS` PIL hanya memberi peringatan.
/// Dicek sebelum piksel didekode, jadi header raksasa tidak pernah dialokasikan (review G2 C-1).
fn decompression_bomb_check((width, height): (u32, u32)) -> Result<(), String> {
    let pixels = u64::from(width.max(1)) * u64::from(height.max(1));
    if pixels > 2 * MAX_IMAGE_PIXELS {
        return Err(format!(
            "Image size ({pixels} pixels) exceeds limit of {} pixels, could be decompression bomb DOS attack.",
            2 * MAX_IMAGE_PIXELS
        ));
    }
    Ok(())
}

/// `Image.open(io.BytesIO(content))`: format dikenali dari isi (bukan nama berkas), header dibaca, lalu
/// `_decompression_bomb_check`. Sesudah itu `Limits` bawaan crate `image` dipasang ke decoder; cek batas itu
/// menunggu sampai sesudah cek bom supaya galatnya `DecompressionBombError` seperti PIL, bukan galat batas crate.
///
/// Review G3 B-3: di image 0.25 `set_limits` PNG/JPEG hanya memeriksa dimensi (`max_image_width`/`height`, tanpa
/// batas lebar/tinggi di `Limits::default`), dan `DynamicImage::from_decoder` tidak memesan `Limits::reserve`
/// (hanya `ImageReader::decode` yang memesan). Jadi batas alokasi 512 MiB **tidak** menahan buffer dekode di jalur
/// ini: di bawah ambang PIL gambar didekode seperti PIL, dengan memori per request sampai ±1,43 GB (`Rgba16` pada
/// 178,9 juta piksel) ditambah salinan konversi (DEV-35). `optimize_image` (`load_from_memory`) tetap memakai batas
/// 512 MiB.
fn open(content: &[u8]) -> FrappeResult<impl ImageDecoder + '_> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(content))
        .with_guessed_format()
        .map_err(|e| unidentified(&e))?;
    if reader.format().is_none() {
        return Err(unidentified(&"format tidak dikenal"));
    }
    reader.no_limits();
    let mut decoder = reader.into_decoder().map_err(|e| unidentified(&e))?;
    decompression_bomb_check(decoder.dimensions())
        .map_err(|m| FrappeError::new(ExcType::DecompressionBombError, m))?;
    decoder
        .set_limits(image::Limits::default())
        .map_err(|e| unidentified(&e))?;
    Ok(decoder)
}

/// `strip_exif_data(content, "image/jpeg")` (dipanggil `File.save_file` bila nama berkas bertipe `image/jpeg`): isi
/// tanpa EXIF dikembalikan apa adanya apa pun formatnya (PNG/WebP bernama `.jpg` juga, review G2 C-4); selain itu
/// orientasi EXIF diterapkan ke piksel, mode beralfa/palet (`RGBA`, `LA`, `P`) dikomposit ke latar putih, lalu
/// disimpan ulang sebagai JPEG tanpa EXIF (kualitas bawaan PIL 75). Format yang dibuka PIL tetapi tidak ada di fitur
/// crate (`jpeg`, `png`, `gif`, `webp`) ditolak `UnidentifiedImageError` (DEV-35). PNG grayscale 16-bit (mode PIL
/// `I;16`) ber-EXIF gagal `OSError` seperti `JpegImagePlugin._save` (review G3 B-5, `pil_mode_not_jpeg_writable`).
/// CPU-berat: pemanggil async menjalankannya di `spawn_blocking`.
pub fn strip_exif_data(content: &[u8]) -> FrappeResult<Vec<u8>> {
    let mut decoder = open(content)?;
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
    if let Some(mode) = pil_mode_not_jpeg_writable(content) {
        return Err(FrappeError::new(
            ExcType::OSError,
            format!("cannot write mode {mode} as JPEG"),
        ));
    }
    let rgb = match img {
        image::DynamicImage::ImageRgb8(_) | image::DynamicImage::ImageLuma8(_) => img,
        other if other.color().has_alpha() => on_white(&other),
        other => image::DynamicImage::ImageRgb8(other.to_rgb8()),
    };
    let mut out = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 75);
    rgb.write_with_encoder(enc).map_err(|e| unidentified(&e))?;
    Ok(out)
}

/// Mode PIL hasil `Image.open` yang tidak bisa ditulis encoder JPEG PIL: `JpegImagePlugin._save` mencari
/// `RAWMODE[im.mode]` (`1`, `L`, `RGB`, `RGBX`, `CMYK`, `YCbCr`) dan selain itu `OSError(f"cannot write mode
/// {im.mode} as JPEG")` (Pillow 13.0.0 di oracle; review G3 B-5). `strip_exif_data` hanya mengomposit `RGBA`/`LA`/`P`,
/// jadi dari format yang dibuka crate (jpeg, png, gif, webp) satu-satunya mode yang gagal adalah PNG grayscale 16-bit:
/// `PngImagePlugin._MODES[(16, 0)]` = `("I;16", "I;16B")`, juga bila ada `tRNS` (mode tetap `I;16`). Crate `image`
/// mendekodenya sebagai `Luma16`, atau `LumaA16` bila ada `tRNS` (ekspansi transparansi), jadi mode dibaca dari IHDR
/// (bit depth, color type), bukan dari `DynamicImage`. PNG RGB/LA/RGBA 16-bit dibuka PIL sebagai `RGB`/`LA`/`RGBA`.
fn pil_mode_not_jpeg_writable(content: &[u8]) -> Option<&'static str> {
    // Signature (8), lalu chunk pertama: panjang (4), "IHDR" (4), lebar (4), tinggi (4), bit depth (1), color type (1).
    let rest = content.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    if rest.get(4..8)? != b"IHDR" {
        return None;
    }
    let (depth, color) = (*rest.get(16)?, *rest.get(17)?);
    (depth == 16 && color == 0).then_some("I;16")
}

/// `Image.alpha_composite(Image.new("RGBA", size, "white"), img.convert("RGBA")).convert("RGB")`.
fn on_white(img: &image::DynamicImage) -> image::DynamicImage {
    let mut rgba = img.to_rgba8();
    for px in rgba.pixels_mut() {
        let a = u32::from(px.0[3]);
        for c in &mut px.0[..3] {
            // c * a / 255 + 255 * (255 - a) / 255, dibulatkan.
            let v = (u32::from(*c) * a + 255 * (255 - a) + 127) / 255;
            *c = u8::try_from(v).unwrap_or(u8::MAX);
        }
        px.0[3] = 255;
    }
    image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(rgba).to_rgb8())
}

/// `PIL.UnidentifiedImageError` (subkelas `OSError`) untuk isi yang tidak bisa dibaca.
fn unidentified(e: &dyn std::fmt::Display) -> FrappeError {
    FrappeError::new(
        ExcType::UnidentifiedImageError,
        format!("cannot identify image file ({e})"),
    )
}

/// `optimize_image(content, content_type, max_width, max_height)` (52-84): `thumbnail` (LANCZOS, rasio
/// dipertahankan, tidak diperbesar) ke `max(min(max, sisi * 0.8), 200)`, simpan ulang (JPEG kualitas 85); hasil
/// dipakai hanya bila lebih kecil. Gagal = `Err(pesan)` untuk `msgprint("Failed to optimize image: ...")` dan isi
/// asli dipakai. EXIF tidak disalin (DEV-35); GIF animasi hanya frame pertama (DEV-35). CPU-berat: pemanggil async
/// menjalankannya di `spawn_blocking`.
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
    let mut reader = image::ImageReader::new(std::io::Cursor::new(content))
        .with_guessed_format()
        .map_err(|e| format!("cannot identify image file ({e})"))?;
    reader.no_limits();
    // `Image.open` -> `_decompression_bomb_check` lebih dulu (review G2 C-1).
    if let Ok((w, h)) = reader.into_dimensions() {
        decompression_bomb_check((w, h))?;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// JPEG `w`x`h` (RGB abu-abu), opsional dengan APP1 EXIF berisi Orientation (`0x0112`) saja.
    fn jpeg(w: u32, h: u32, orientation: Option<u16>) -> Vec<u8> {
        let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            w,
            h,
            image::Rgb([200, 100, 50]),
        ));
        let mut out = Vec::new();
        img.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
            &mut out, 90,
        ))
        .unwrap();
        let Some(o) = orientation else { return out };
        let mut exif = b"Exif\0\0MM\0*\0\0\0\x08\0\x01".to_vec();
        exif.extend_from_slice(&[0x01, 0x12, 0x00, 0x03, 0, 0, 0, 1]);
        exif.extend_from_slice(&o.to_be_bytes());
        exif.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        let len = u16::try_from(exif.len() + 2).unwrap();
        let mut seg = vec![0xFF, 0xE1];
        seg.extend_from_slice(&len.to_be_bytes());
        seg.extend_from_slice(&exif);
        out.splice(2..2, seg);
        out
    }

    /// Tambal tinggi/lebar di segmen SOF0 (`FFC0 len p h h w w`) seperti berkas uji reviewer (`mkjpeg.py`).
    fn patch_sof(mut b: Vec<u8>, w: u16, h: u16) -> Vec<u8> {
        let i = b.windows(2).position(|x| x == [0xFF, 0xC0]).unwrap();
        b[i + 5..i + 7].copy_from_slice(&h.to_be_bytes());
        b[i + 7..i + 9].copy_from_slice(&w.to_be_bytes());
        b
    }

    fn dims(b: &[u8]) -> (u32, u32) {
        let img = image::load_from_memory(b).unwrap();
        (img.width(), img.height())
    }

    #[test]
    fn exif_orientasi_diterapkan_lalu_dibuang() {
        let src = jpeg(8, 4, Some(6));
        let out = strip_exif_data(&src).unwrap();
        assert_ne!(out, src);
        assert_eq!(dims(&out), (4, 8));
        let mut dec = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(&out)).unwrap();
        assert!(dec.exif_metadata().unwrap().is_none_or(|x| x.is_empty()));
        // Tanpa EXIF: byte sama.
        let plain = jpeg(8, 4, None);
        assert_eq!(strip_exif_data(&plain).unwrap(), plain);
    }

    /// Review G2 C-1: header 13500x13500 (182.250.000 piksel) ditolak `DecompressionBombError` dengan teks PIL
    /// sebelum piksel didekode (tanpa alokasi w*h*3), dengan maupun tanpa EXIF; 65535x65535 juga.
    #[test]
    fn bom_dekompresi_ditolak_sebelum_dekode() {
        for src in [
            patch_sof(jpeg(16, 16, Some(6)), 13500, 13500),
            patch_sof(jpeg(16, 16, None), 13500, 13500),
            patch_sof(jpeg(16, 16, Some(1)), 65535, 65535),
        ] {
            let t = std::time::Instant::now();
            let err = strip_exif_data(&src).unwrap_err();
            assert!(
                t.elapsed() < std::time::Duration::from_secs(2),
                "{:?}",
                t.elapsed()
            );
            assert_eq!(err.exc, ExcType::DecompressionBombError);
            assert!(
                err.message.ends_with(
                    "pixels) exceeds limit of 178956970 pixels, could be decompression bomb DOS attack."
                ),
                "{}",
                err.message
            );
        }
        let err = strip_exif_data(&patch_sof(jpeg(16, 16, None), 13500, 13500)).unwrap_err();
        assert_eq!(
            err.message,
            "Image size (182250000 pixels) exceeds limit of 178956970 pixels, could be decompression bomb DOS \
             attack."
        );
        // Tepat di batas (13377x13378 = 178.957.506 > batas; 13377x13377 = 178.944.129 <= batas): hanya header
        // yang dibaca untuk isi tanpa EXIF, jadi lolos apa adanya.
        let ok = patch_sof(jpeg(16, 16, None), 13377, 13377);
        assert_eq!(strip_exif_data(&ok).unwrap(), ok);
        assert_eq!(
            strip_exif_data(&patch_sof(jpeg(16, 16, None), 13377, 13378))
                .unwrap_err()
                .exc,
            ExcType::DecompressionBombError
        );
        // optimize_image: `Image.open` di dalam try -> pesan untuk msgprint "Failed to optimize image: ...".
        let e = optimize_image(
            &patch_sof(jpeg(16, 16, None), 13500, 13500),
            "image/jpeg",
            1024.0,
            768.0,
        )
        .unwrap_err();
        assert!(e.starts_with("Image size (182250000 pixels)"), "{e}");
    }

    /// CRC-32 PNG (ISO-HDLC) untuk chunk uji.
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    (c >> 1) ^ 0xEDB8_8320
                } else {
                    c >> 1
                };
            }
        }
        !c
    }

    /// PNG `w`x`h` bitdepth 16 RGB hanya sampai header (IHDR, IDAT kosong, IEND): cukup untuk `open`.
    fn png16_header(w: u32, h: u32) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |kind: &[u8], data: &[u8]| {
            out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
            let mut body = kind.to_vec();
            body.extend_from_slice(data);
            out.extend_from_slice(&body);
            out.extend_from_slice(&crc32(&body).to_be_bytes());
        };
        let mut ihdr = w.to_be_bytes().to_vec();
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[16, 2, 0, 0, 0]);
        chunk(b"IHDR", &ihdr);
        chunk(b"IDAT", &[]);
        chunk(b"IEND", &[]);
        out
    }

    /// PNG dari `img` (encoder crate) dengan chunk `extra` (`(jenis, data)`) disisipkan sesudah IHDR (byte 33).
    fn png_with(img: &image::DynamicImage, extra: &[(&[u8], &[u8])]) -> Vec<u8> {
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let mut chunks = Vec::new();
        for (kind, data) in extra {
            chunks.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
            let mut body = kind.to_vec();
            body.extend_from_slice(data);
            chunks.extend_from_slice(&body);
            chunks.extend_from_slice(&crc32(&body).to_be_bytes());
        }
        png.splice(33..33, chunks);
        png
    }

    /// Isi chunk `eXIf` (TIFF big-endian, Orientation 6) seperti berkas uji review G3 B-5.
    const EXIF_O6: &[u8] = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";

    /// Review G3 B-5: PNG grayscale 16-bit ber-EXIF (PIL `I;16`, juga dengan `tRNS`) gagal `OSError: cannot write mode
    /// I;16 as JPEG` seperti `JpegImagePlugin._save` (diperiksa dengan Pillow 13.0.0 di container oracle); tanpa EXIF
    /// isinya dikembalikan apa adanya. PNG RGB/LA 16-bit dan gray 8-bit ber-EXIF tetap menjadi JPEG.
    #[test]
    fn png_gray16_ber_exif_oserror_seperti_pil() {
        let gray16 = image::DynamicImage::ImageLuma16(image::ImageBuffer::from_fn(8, 8, |x, y| {
            image::Luma([u16::try_from(x * 8000 + y * 500).unwrap()])
        }));
        for extra in [
            &[(&b"eXIf"[..], EXIF_O6)][..],
            &[(&b"eXIf"[..], EXIF_O6), (&b"tRNS"[..], &[0u8, 0][..])][..],
        ] {
            let src = png_with(&gray16, extra);
            assert_eq!(pil_mode_not_jpeg_writable(&src), Some("I;16"));
            let err = strip_exif_data(&src).unwrap_err();
            assert_eq!(err.exc, ExcType::OSError);
            assert_eq!(err.message, "cannot write mode I;16 as JPEG");
        }
        let plain = png_with(&gray16, &[]);
        assert_eq!(strip_exif_data(&plain).unwrap(), plain);
        for img in [
            image::DynamicImage::ImageRgb16(image::ImageBuffer::from_pixel(
                8,
                8,
                image::Rgb([1000u16, 20000, 60000]),
            )),
            image::DynamicImage::ImageLumaA16(image::ImageBuffer::from_pixel(
                8,
                8,
                image::LumaA([30000u16, 40000]),
            )),
            image::DynamicImage::ImageLuma8(image::ImageBuffer::from_pixel(
                8,
                8,
                image::Luma([77u8]),
            )),
        ] {
            let src = png_with(&img, &[(b"eXIf", EXIF_O6)]);
            assert_eq!(pil_mode_not_jpeg_writable(&src), None, "{:?}", img.color());
            let out = strip_exif_data(&src).unwrap();
            assert_eq!(&out[..2], b"\xFF\xD8", "{:?}", img.color());
        }
        // Bukan PNG atau IHDR terpotong: bukan urusan cek ini.
        assert_eq!(pil_mode_not_jpeg_writable(b"\x89PNG\r\n\x1a\n\0\0"), None);
        assert_eq!(pil_mode_not_jpeg_writable(&jpeg(4, 4, Some(6))), None);
    }

    /// Review G3 B-3 (DEV-35): di bawah ambang PIL, `open` (jalur `strip_exif_data`) tidak menolak gambar yang buffer
    /// dekodenya > 512 MiB; `Limits::default` lewat `set_limits` hanya memeriksa dimensi. Seperti PIL, piksel tetap
    /// didekode (bukti reviewer: PNG 9500x9500 16-bit ber-eXIf 200). Uji ini tidak mendekode piksel.
    #[test]
    fn open_tidak_membatasi_buffer_di_bawah_ambang_pil() {
        let png = png16_header(9500, 9500);
        let decoder = open(&png).unwrap();
        assert_eq!(decoder.dimensions(), (9500, 9500));
        assert!(decoder.total_bytes() > 512 * 1024 * 1024);
        assert!(decompression_bomb_check((9500, 9500)).is_ok());
        // Di atas ambang: `DecompressionBombError` sebelum dekode.
        let err = open(&png16_header(13500, 13500)).err().unwrap();
        assert_eq!(err.exc, ExcType::DecompressionBombError);
    }

    /// Review G2 C-4: PNG/WebP bernama `.jpg` (format dikenali dari isi seperti `Image.open`) tanpa EXIF dikembalikan
    /// byte demi byte; isi bukan gambar `UnidentifiedImageError`.
    #[test]
    fn format_dari_isi_bukan_nama() {
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            8,
            8,
            image::Rgba([1, 2, 3, 128]),
        ));
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert_eq!(strip_exif_data(&png).unwrap(), png);
        let mut webp = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut webp),
            image::ImageFormat::WebP,
        )
        .unwrap();
        assert_eq!(strip_exif_data(&webp).unwrap(), webp);
        for junk in [&b"bukan gambar\n"[..], b"", b"\xFF\xD8\xFF"] {
            let err = strip_exif_data(junk).unwrap_err();
            assert_eq!(err.exc, ExcType::UnidentifiedImageError, "{junk:?}");
            assert_eq!(err.exc.parent(), Some(ExcType::OSError));
            assert!(err.message.starts_with("cannot identify image file"));
        }
    }

    #[test]
    fn alfa_dikomposit_ke_putih() {
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(2, 1, |x, _| {
            if x == 0 {
                image::Rgba([0, 0, 0, 0])
            } else {
                image::Rgba([0, 0, 0, 255])
            }
        }));
        let out = on_white(&img).to_rgb8();
        assert_eq!(out.get_pixel(0, 0).0, [255, 255, 255]);
        assert_eq!(out.get_pixel(1, 0).0, [0, 0, 0]);
    }
}
