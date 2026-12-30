//! `utils/image.py` with the crate `image` (U5 a, DEV-35): `strip_exif_data` (27-49). The encoder's output bytes
//! differ from PIL, so `content_hash` and `file_size` of a processed file differ too (DEV-35).
//!
//! The entry points are [`strip_exif`] and [`optimize`]: both estimate the working memory from the header, reject
//! an image that exceeds [`IMAGE_WORK_BYTES`], then reserve the estimated amount from the budget of the process
//! before the pixels are decoded.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::{Arc, LazyLock};

use image::metadata::Orientation;
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageFormat};
use karat_core::limits::{IMAGE_WAIT, IMAGE_WORK_BYTES, JPEG_XMP_STEPS};
use karat_core::{ExcType, FrappeError, FrappeResult};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// `PIL.Image.MAX_IMAGE_PIXELS` (`int(1024 * 1024 * 1024 // 4 // 3)`).
const MAX_IMAGE_PIXELS: u64 = 1024 * 1024 * 1024 / 4 / 3;

/// Limit of metadata chunks and the PNG row buffer while the header is read (the default of `png::Limits`).
const METADATA_BYTES: u64 = 64 * 1024 * 1024;

/// Bytes of Huffman tables that the WebP decoder holds per byte of lossless bitstream, at most: one tree with a 2
/// KiB table plus its bookkeeping, from about 89 bits.
const WEBP_TABLE_RATIO: u64 = 200;

const MIB: u64 = 1024 * 1024;

/// Working memory budget for images of one process, one permit per MiB. Reservations queue in order, so normal
/// photos run together and large images take turns.
static IMAGE_MEMORY: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(mib(IMAGE_WORK_BYTES) as usize)));

fn mib(bytes: u64) -> u32 {
    u32::try_from(bytes.div_ceil(MIB)).unwrap_or(u32::MAX)
}

/// Reserve `bytes` of working memory; released when the permit is dropped. A reservation holds its site DB
/// connection while it waits, so one that gets nothing within [`IMAGE_WAIT`] is rejected with 503 and its request
/// fails: the file is not stored.
async fn reserve(bytes: u64) -> FrappeResult<OwnedSemaphorePermit> {
    let permit = Arc::clone(&IMAGE_MEMORY).acquire_many_owned(mib(bytes));
    match tokio::time::timeout(IMAGE_WAIT, permit).await {
        Ok(permit) => permit.map_err(FrappeError::internal),
        Err(_) => Err(FrappeError::throw(
            ExcType::ServiceUnavailableError,
            "The server is busy processing other images. Please try again in a moment.",
        )),
    }
}

/// Estimated working memory of one image.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Work {
    /// The part that follows the size of the image.
    pixels: u64,
    /// Upper limit of the WebP Huffman tables. A normal image uses far less, so this estimate never rejects.
    tables: u64,
}

impl Work {
    /// The amount to reserve when `more` further bytes are needed. Above [`IMAGE_WORK_BYTES`] it is rejected, unless
    /// because of `tables`: such an image reserves the whole budget and runs alone.
    fn check(self, more: u64) -> Result<u64, String> {
        let bytes = self.pixels.saturating_add(more);
        if bytes > IMAGE_WORK_BYTES {
            return Err(format!(
                "Image is too large to process: it needs {} MB of memory, the limit is {} MB",
                bytes.div_ceil(MIB),
                IMAGE_WORK_BYTES / MIB
            ));
        }
        Ok(bytes.saturating_add(self.tables).min(IMAGE_WORK_BYTES))
    }
}

/// `Image._decompression_bomb_check(size)` as run by `Image.open`: `DecompressionBombError` when the number of
/// pixels in the header exceeds `2 * MAX_IMAGE_PIXELS` (178,956,970); above `MAX_IMAGE_PIXELS` PIL only gives a
/// warning. Checked before the pixels are decoded, so a giant header is never allocated (review G2 C-1).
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

/// Errors of [`open`]: the contents are not a known image, exceed PIL's pixel limit, or exceed [`JPEG_XMP_STEPS`].
enum OpenError {
    Unidentified(String),
    Bomb(String),
    Metadata,
}

const METADATA_MESSAGE: &str =
    "Image is too large to process: its metadata is split into too many parts";

impl From<OpenError> for FrappeError {
    fn from(e: OpenError) -> Self {
        match e {
            OpenError::Unidentified(e) => unidentified(&e),
            OpenError::Bomb(m) => FrappeError::new(ExcType::DecompressionBombError, m),
            OpenError::Metadata => FrappeError::new(ExcType::ValidationError, METADATA_MESSAGE),
        }
    }
}

impl From<OpenError> for String {
    fn from(e: OpenError) -> Self {
        match e {
            OpenError::Unidentified(e) => format!("cannot identify image file ({e})"),
            OpenError::Bomb(m) => m,
            OpenError::Metadata => METADATA_MESSAGE.to_owned(),
        }
    }
}

/// `Image.open(io.BytesIO(content))`: the format is recognised from the contents (not the file name), the header is
/// read, then `_decompression_bomb_check`. [`decode_work`] is returned with the decoder.
/// `DynamicImage::from_decoder` does not call `Limits::reserve` (review G3 B-3), so `Limits` only holds back
/// metadata chunks and the PNG row buffer while the header is read, then the intermediate GIF frame while decoding.
fn open(content: &[u8]) -> Result<(Work, impl ImageDecoder + '_), OpenError> {
    let un = |e: &dyn std::fmt::Display| OpenError::Unidentified(e.to_string());
    let mut reader = image::ImageReader::new(std::io::Cursor::new(content))
        .with_guessed_format()
        .map_err(|e| un(&e))?;
    let Some(format) = reader.format() else {
        return Err(un(&"unknown format"));
    };
    if format == ImageFormat::Jpeg && jpeg_xmp_steps(content) > JPEG_XMP_STEPS {
        return Err(OpenError::Metadata);
    }
    let mut limits = image::Limits::no_limits();
    limits.max_alloc = Some(png_header_bytes(content).unwrap_or(METADATA_BYTES));
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().map_err(|e| un(&e))?;
    decompression_bomb_check(decoder.dimensions()).map_err(OpenError::Bomb)?;
    let work = decode_work(content, format, &mut decoder)
        .ok_or_else(|| un(&"the WebP structure does not match its content"))?;
    limits.max_alloc = Some(work.pixels);
    decoder.set_limits(limits).map_err(|e| un(&e))?;
    Ok((work, decoder))
}

/// Upper limit of the decoding memory: the pixel buffer, plus JPEG coefficients, six rows and the ICC profile of
/// PNG, the GIF frame (RGBA and its indexes), or the frame, alpha, canvas, and tables of WebP. Not counted: the
/// file contents and their copy in the decoder, and row buffers other than PNG (the measured peak of 15 samples of
/// 2000x1500 of all kinds is at most 1.7 MB above this estimate; a JPEG 65,535 pixels wide about 26 MB). `None` for
/// a WebP that its decoder is certain to reject.
fn decode_work(
    content: &[u8],
    format: ImageFormat,
    decoder: &mut impl ImageDecoder,
) -> Option<Work> {
    let size = decoder.dimensions();
    let area = |(w, h): (u32, u32)| u64::from(w) * u64::from(h);
    let pixels = decoder.total_bytes();
    let mut tables = 0;
    let more = match format {
        ImageFormat::Jpeg => jpeg_coefficient_bytes(content, size),
        ImageFormat::Png => {
            let height = u64::from(size.1.max(1));
            let icc = decoder.icc_profile().ok().flatten().unwrap_or_default();
            pixels / height * height.min(6) + icc.len() as u64
        }
        ImageFormat::Gif => {
            let frame = gif_first(content).and_then(|at| gif_size(content, at));
            5 * area(frame.unwrap_or(size))
        }
        _ => {
            let webp = webp_layout(content, size)?;
            tables = WEBP_TABLE_RATIO * webp.lossless as u64;
            let canvas = if webp.animated { 5 } else { 0 };
            2 * pixels + canvas * area(size)
        }
    };
    Some(Work {
        pixels: pixels.saturating_add(more),
        tables,
    })
}

/// Memory limit of the PNG header: one row (at most eight bytes per pixel), text and EXIF chunks as large as their
/// contents in the file, and about 1 MiB for compressed ones. A larger ICC profile is ignored, like PIL
/// (`MAX_TEXT_CHUNK` with `LOAD_TRUNCATED_IMAGES`). `None` = not a PNG.
fn png_header_bytes(content: &[u8]) -> Option<u64> {
    let width = content.strip_prefix(b"\x89PNG\r\n\x1a\n")?.get(8..12)?;
    let width = u32::from_be_bytes(width.try_into().ok()?);
    Some((MIB + 3 * content.len() as u64 + 8 * u64::from(width)).min(METADATA_BYTES))
}

/// Steps the JPEG decoder takes to reassemble extended XMP: all its pieces are walked again at every marker.
/// Counted from the markers and pieces in the whole contents, so it does not depend on the arrangement of the
/// segments.
fn jpeg_xmp_steps(content: &[u8]) -> u64 {
    let (mut markers, mut parts) = (0u64, 0u64);
    for (at, pair) in content.windows(2).enumerate() {
        if pair[0] != 0xFF || matches!(pair[1], 0 | 0xFF) {
            continue;
        }
        markers += 1;
        let body = || content.get(at + 4..).unwrap_or_default();
        if pair[1] == 0xE1 && body().starts_with(b"http://ns.adobe.com/xmp/extension/\0") {
            parts += 1;
        }
    }
    markers * parts
}

/// Bytes of DCT coefficients that the decoder holds until all scans are read: two bytes per sample of all
/// components, for progressive JPEG (SOF2) and baseline JPEG whose first scan does not contain all components. 0
/// for other baseline JPEG. A segment arrangement that the decoder may read in another way counts as progressive,
/// four components without subsampling.
fn jpeg_coefficient_bytes(content: &[u8], size: (u32, u32)) -> u64 {
    jpeg_coefficients(content, size).unwrap_or_else(|| {
        let (w, h) = (size.0.next_multiple_of(32), size.1.next_multiple_of(32));
        u64::from(w) * u64::from(h) * 2 * 4
    })
}

fn jpeg_coefficients(content: &[u8], (w, h): (u32, u32)) -> Option<u64> {
    let (mut at, mut frame) = (2, None);
    loop {
        let &[0xFF, marker] = content.get(at..at + 2)? else {
            return None;
        };
        if marker == 0xFF {
            at += 1;
            continue;
        }
        let len = usize::from(u16::from_be_bytes(
            content.get(at + 2..at + 4)?.try_into().ok()?,
        ));
        let segment = content.get(at + 4..at + 2 + len)?;
        match marker {
            // No length according to the standard, but the decoder reads the next two bytes as a length.
            0x00 | 0x01 | 0xD0..=0xD9 => return None,
            // The decoder skips an APP0 of this length one byte too far.
            0xE0 if len == 6 => return None,
            0xC0..=0xC2 => {
                // Precision (1), height (2), width (2), number of components (1), then per component: id, H<<4|V,
                // table.
                let factors: Vec<(u32, u32)> = segment
                    .get(6..)?
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|c| (u32::from(c[1] >> 4), u32::from(c[1] & 15)))
                    .collect();
                let h_max = factors.iter().map(|f| f.0).max()?.max(1);
                let v_max = factors.iter().map(|f| f.1).max()?.max(1);
                let blocks: u32 = factors.iter().map(|f| f.0 * f.1).sum();
                let mcus = u64::from(w.div_ceil(8 * h_max)) * u64::from(h.div_ceil(8 * v_max));
                frame = Some((
                    marker == 0xC2,
                    factors.len(),
                    mcus * u64::from(blocks) * 64 * 2,
                ));
            }
            0xDA => {
                let (progressive, components, bytes) = frame?;
                let whole = progressive || usize::from(*segment.first()?) != components;
                return Some(if whole { bytes } else { 0 });
            }
            _ => {}
        }
        at += 2 + len;
    }
}

fn gif_palette(flags: u8) -> usize {
    if flags & 0x80 == 0 {
        0
    } else {
        6 << (flags & 7)
    }
}

/// Position after the length-prefixed sub-blocks at `at`, which end with an empty sub-block.
fn gif_skip(content: &[u8], mut at: usize) -> Option<usize> {
    while let n @ 1.. = usize::from(*content.get(at)?) {
        at += 1 + n;
    }
    Some(at + 1)
}

/// Position of the first frame descriptor, starting from the block at `at`; extensions before it are skipped.
fn gif_frame(content: &[u8], mut at: usize) -> Option<usize> {
    while *content.get(at)? == 0x21 {
        at = gif_skip(content, at + 2)?;
    }
    (*content.get(at)? == 0x2C).then_some(at)
}

fn gif_first(content: &[u8]) -> Option<usize> {
    gif_frame(content, 13 + gif_palette(*content.get(10)?))
}

/// Size of the frame whose descriptor is at `at`; it does not have to fit the canvas.
fn gif_size(content: &[u8], at: usize) -> Option<(u32, u32)> {
    let side = |at: usize| {
        let b = content.get(at..at + 2)?;
        Some(u32::from(u16::from_le_bytes(b.try_into().ok()?)))
    };
    Some((side(at + 5)?, side(at + 7)?))
}

/// GIF with more than one frame.
fn gif_animated(content: &[u8]) -> bool {
    let second = || {
        let at = gif_first(content)?;
        let data = at + 11 + gif_palette(*content.get(at + 9)?);
        gif_frame(content, gif_skip(content, data)?)
    };
    content.starts_with(b"GIF8") && second().is_some()
}

/// WebP by the chunks that its decoder will use.
struct Webp {
    animated: bool,
    /// Length of the lossless bitstream that is decoded (the image, or compressed alpha).
    lossless: usize,
}

/// Chunks whose contents the WebP decoder reads.
const WEBP_CHUNKS: [&[u8]; 8] = [
    b"VP8 ", b"VP8L", b"ALPH", b"ANIM", b"ANMF", b"ICCP", b"EXIF", b"XMP ",
];

/// The layout of this WebP. `None` when a chunk that will be read runs past the end of the contents (the decoder
/// allocates as much memory as the written length; libwebp rejects it too), or when the size in the lossy bitstream
/// that will be decoded differs from the frame size in the file header: the decoder allocates memory by that
/// bitstream, and rejects the image only after decoding it.
fn webp_layout(content: &[u8], canvas: (u32, u32)) -> Option<Webp> {
    let int = |at: usize, len: usize| {
        let b = content.get(at..at + len)?;
        Some(b.iter().rev().fold(0, |n, b| n << 8 | u32::from(*b)))
    };
    // Kind of the chunk at `at`, the position of its contents, and the position of the next chunk.
    let chunk = |at: usize| {
        let len = usize::try_from(int(at + 4, 4)?).ok()?;
        let body = at + 8..at + 8 + len;
        Some((
            content.get(at..at + 4)?,
            body,
            at + 8 + len.next_multiple_of(2),
        ))
    };
    // Contents of `VP8 `: frame tag (3), start code (3), width and height (14 bits each).
    let lossy = |at: usize| Some((int(at + 6, 2)? & 0x3FFF, int(at + 8, 2)? & 0x3FFF));
    let alpha = |body: &Range<usize>| match content.get(body.start) {
        Some(info) if info & 3 == 1 => body.len(),
        _ => 0,
    };
    let (kind, body, mut at) = chunk(12)?;
    if kind != b"VP8X" {
        let lossless = if kind == b"VP8L" { body.len() } else { 0 };
        return Some(Webp {
            animated: false,
            lossless,
        });
    }
    // What the decoder uses: the first chunk of each kind, then the first two chunks in the first animation frame.
    let mut chunks: HashMap<&[u8], Range<usize>> = HashMap::new();
    let mut add = |kind, body| {
        if WEBP_CHUNKS.contains(&kind) {
            chunks.entry(kind).or_insert(body);
        }
    };
    let end = at + usize::try_from(int(4, 4)?).ok()?.saturating_sub(12);
    let mut frame: Option<Range<usize>> = None;
    while at < end
        && let Some((kind, body, next)) = chunk(at)
    {
        if kind == b"ANMF" && frame.is_none() {
            frame = Some(body.clone());
        }
        add(kind, body);
        at = next;
    }
    if let Some(frame) = &frame {
        let mut at = frame.start + 16;
        for _ in 0..2 {
            let (kind, body, next) = chunk(at)?;
            add(kind, body);
            at = next;
            if at + 8 > frame.end {
                break;
            }
        }
    }
    if chunks.values().any(|body| body.end > content.len()) {
        return None;
    }
    let get = |kind: &[u8]| chunks.get(kind);
    if content.get(20)? & 2 != 0 {
        let frame = frame?;
        let size = (int(frame.start + 6, 3)? + 1, int(frame.start + 9, 3)? + 1);
        let (kind, body, next) = chunk(frame.start + 16)?;
        let (bits, lossless) = match kind {
            b"VP8 " => (lossy(body.start)?, 0),
            b"ALPH" => (lossy(next + 8)?, alpha(&body)),
            _ => (size, body.len()),
        };
        return (bits == size).then_some(Webp {
            animated: true,
            lossless,
        });
    }
    // Without `VP8 ` the image is lossless; the decoder compares its size before it decodes.
    let lossless = match (get(b"VP8L"), get(b"VP8 ")) {
        (Some(body), _) => body.len(),
        (None, Some(body)) if lossy(body.start)? == canvas => get(b"ALPH").map_or(0, alpha),
        _ => return None,
    };
    Some(Webp {
        animated: false,
        lossless,
    })
}

/// An image whose pixels are computed when the encoder reads them, without a second buffer.
struct View<F> {
    size: (u32, u32),
    pixel: F,
}

impl<P: image::Pixel, F: Fn(u32, u32) -> P> GenericImageView for View<F> {
    type Pixel = P;

    fn dimensions(&self) -> (u32, u32) {
        self.size
    }

    fn get_pixel(&self, x: u32, y: u32) -> P {
        (self.pixel)(x, y)
    }
}

/// Size after `ImageOps.exif_transpose`, and the source coordinates of the resulting pixel `(x, y)`.
fn upright(o: Orientation, (w, h): (u32, u32)) -> ((u32, u32), impl Fn(u32, u32) -> (u32, u32)) {
    let turned = matches!(
        o,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    let size = if turned { (h, w) } else { (w, h) };
    (size, move |x, y| match o {
        Orientation::NoTransforms => (x, y),
        Orientation::Rotate90 => (y, h - 1 - x),
        Orientation::Rotate180 => (w - 1 - x, h - 1 - y),
        Orientation::Rotate270 => (w - 1 - y, x),
        Orientation::FlipHorizontal => (w - 1 - x, y),
        Orientation::FlipVertical => (x, h - 1 - y),
        Orientation::Rotate90FlipH => (y, x),
        Orientation::Rotate270FlipH => (w - 1 - y, h - 1 - x),
    })
}

/// [`strip_exif_data`] in a blocking thread with reserved memory. `None` = no EXIF, the contents are used as is.
pub async fn strip_exif<C>(content: Arc<C>) -> FrappeResult<Option<Vec<u8>>>
where
    C: AsRef<[u8]> + Send + Sync + 'static,
{
    let c = Arc::clone(&content);
    let Some(work) = karat_http::tasks::blocking(move || strip_work((*c).as_ref())).await?? else {
        return Ok(None);
    };
    let permit = reserve(work).await?;
    karat_http::tasks::blocking(move || {
        let _permit = permit;
        strip_exif_data((*content).as_ref())
    })
    .await?
}

/// Working memory of [`strip_exif_data`]; `None` = no EXIF. An image above the limit is rejected: letting it
/// through would mean that metadata that was asked to be removed is still stored.
fn strip_work(content: &[u8]) -> FrappeResult<Option<u64>> {
    let (work, mut decoder) = open(content)?;
    if !has_exif(&mut decoder)? {
        return Ok(None);
    }
    work.check(0)
        .map(Some)
        .map_err(|m| FrappeError::new(ExcType::ValidationError, m))
}

fn has_exif(decoder: &mut impl ImageDecoder) -> FrappeResult<bool> {
    Ok(decoder
        .exif_metadata()
        .map_err(|e| unidentified(&e))?
        .is_some_and(|x| !x.is_empty()))
}

/// `strip_exif_data(content, "image/jpeg")` (called by `File.save_file` when the file name has type `image/jpeg`):
/// contents without EXIF are returned as is (`None`) whatever the format (also a PNG/WebP named `.jpg`, review G2
/// C-4); otherwise the EXIF orientation is applied to the pixels, modes with alpha/palette (`RGBA`, `LA`, `P`) are
/// composited onto a white background, then saved again as JPEG without EXIF (PIL's default quality 75). A format
/// that PIL opens but that is not in the crate features (`jpeg`, `png`, `gif`, `webp`) is rejected with
/// `UnidentifiedImageError` (DEV-35). A 16-bit grayscale PNG (PIL mode `I;16`) with EXIF fails with `OSError` like
/// `JpegImagePlugin._save` (review G3 B-5, `pil_mode_not_jpeg_writable`). Rotation, compositing, and reduction to 8
/// bits are computed per pixel by [`View`], so only the decode buffer is alive.
fn strip_exif_data(content: &[u8]) -> FrappeResult<Option<Vec<u8>>> {
    let (_, mut decoder) = open(content)?;
    if !has_exif(&mut decoder)? {
        return Ok(None);
    }
    let orientation = decoder.orientation().map_err(|e| unidentified(&e))?;
    let img = DynamicImage::from_decoder(decoder).map_err(|e| unidentified(&e))?;
    if let Some(mode) = pil_mode_not_jpeg_writable(content) {
        return Err(FrappeError::new(
            ExcType::OSError,
            format!("cannot write mode {mode} as JPEG"),
        ));
    }
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 75);
    let (size, source) = upright(orientation, img.dimensions());
    if let DynamicImage::ImageLuma8(gray) = &img {
        let pixel = |x, y| {
            let (x, y) = source(x, y);
            *gray.get_pixel(x, y)
        };
        enc.encode_image(&View { size, pixel })
    } else {
        let pixel = |x, y| {
            let (x, y) = source(x, y);
            on_white(img.get_pixel(x, y))
        };
        enc.encode_image(&View { size, pixel })
    }
    .map_err(|e| unidentified(&e))?;
    Ok(Some(out))
}

/// PIL mode returned by `Image.open` that PIL's JPEG encoder cannot write: `JpegImagePlugin._save` looks up
/// `RAWMODE[im.mode]` (`1`, `L`, `RGB`, `RGBX`, `CMYK`, `YCbCr`) and otherwise raises
/// `OSError(f"cannot write mode {im.mode} as JPEG")` (Pillow 13.0.0 in the oracle; review G3 B-5).
/// `strip_exif_data` composites only `RGBA`/`LA`/`P`, so of the formats the crate opens (jpeg, png, gif, webp) the
/// only mode that fails is 16-bit grayscale PNG: `PngImagePlugin._MODES[(16, 0)]` = `("I;16", "I;16B")`, also with
/// `tRNS` (the mode stays `I;16`). The crate `image` decodes it as `Luma16`, or `LumaA16` with `tRNS` (transparency
/// expansion), so the mode is read from IHDR (bit depth, color type), not from `DynamicImage`. PIL opens 16-bit
/// RGB/LA/RGBA PNG as `RGB`/`LA`/`RGBA`.
fn pil_mode_not_jpeg_writable(content: &[u8]) -> Option<&'static str> {
    // Signature (8), then the first chunk: length (4), "IHDR" (4), width (4), height (4), bit depth (1), color type
    // (1).
    let rest = content.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    if rest.get(4..8)? != b"IHDR" {
        return None;
    }
    let (depth, color) = (*rest.get(16)?, *rest.get(17)?);
    (depth == 16 && color == 0).then_some("I;16")
}

/// `Image.alpha_composite(Image.new("RGBA", size, "white"), img.convert("RGBA")).convert("RGB")` for one pixel.
fn on_white(image::Rgba([r, g, b, a]): image::Rgba<u8>) -> image::Rgb<u8> {
    let a = u32::from(a);
    // c * a / 255 + 255 * (255 - a) / 255, rounded.
    let mix =
        |c: u8| u8::try_from((u32::from(c) * a + 255 * (255 - a) + 127) / 255).unwrap_or(u8::MAX);
    image::Rgb([mix(r), mix(g), mix(b)])
}

/// `PIL.UnidentifiedImageError` (subclass of `OSError`) for contents that cannot be read.
fn unidentified(e: &dyn std::fmt::Display) -> FrappeError {
    FrappeError::new(
        ExcType::UnidentifiedImageError,
        format!("cannot identify image file ({e})"),
    )
}

/// `optimize_image(content, content_type, max_width, max_height)` (52-84) in a blocking thread with reserved
/// memory. Inner layer: `Ok(None)` = the original contents are used (SVG, or the result is not smaller);
/// `Err(message)` for `msgprint("Failed to optimize image: ...")`, the original contents are used too.
pub async fn optimize<C>(
    content: Arc<C>,
    content_type: &str,
    max_width: f64,
    max_height: f64,
) -> FrappeResult<Result<Option<Vec<u8>>, String>>
where
    C: AsRef<[u8]> + Send + Sync + 'static,
{
    let format = match content_type {
        "image/svg+xml" => return Ok(Ok(None)),
        "image/jpeg" => ImageFormat::Jpeg,
        "image/png" => ImageFormat::Png,
        "image/gif" => ImageFormat::Gif,
        "image/webp" => ImageFormat::WebP,
        other => {
            let sub = other.split('/').nth(1).unwrap_or("").to_uppercase();
            return Ok(Err(format!("'{sub}'")));
        }
    };
    let c = Arc::clone(&content);
    let work = karat_http::tasks::blocking(move || {
        let c = (*c).as_ref();
        // The result holds only the first frame, while PIL writes all of them (`save_all`).
        if format == ImageFormat::Gif && gif_animated(c) {
            return Ok(None);
        }
        optimize_work(c, max_width, max_height).map(Some)
    })
    .await?;
    let permit = match work {
        Ok(Some(work)) => reserve(work).await?,
        Ok(None) => return Ok(Ok(None)),
        Err(e) => return Ok(Err(e)),
    };
    karat_http::tasks::blocking(move || {
        let _permit = permit;
        optimize_image((*content).as_ref(), format, max_width, max_height)
    })
    .await
}

/// Largest side of the `thumbnail` result: `max(min(max, side * 0.8), 200)`.
fn thumbnail_box((w, h): (u32, u32), max_width: f64, max_height: f64) -> (f64, f64) {
    (
        max_width.min(f64::from(w) * 0.8).max(200.0),
        max_height.min(f64::from(h) * 0.8).max(200.0),
    )
}

/// Size of the `Image.thumbnail((max_width, max_height))` result: the box is rounded down, the ratio is kept, and
/// an image that already fits is not changed.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn thumbnail_size(size: (u32, u32), max_width: f64, max_height: f64) -> (u32, u32) {
    let (mw, mh) = thumbnail_box(size, max_width, max_height);
    let (x, y) = (mw.floor(), mh.floor());
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    if x >= w && y >= h {
        return size;
    }
    let aspect = w / h;
    // `round_aspect`: the rounding whose ratio is closest to the original ratio.
    let round = |n: f64, off: &dyn Fn(f64) -> f64| {
        let (down, up) = (n.floor(), n.ceil());
        if off(up) < off(down) { up } else { down }.max(1.0)
    };
    let (x, y) = if x / y >= aspect {
        (round(y * aspect, &|n| (aspect - n / y).abs()), y)
    } else {
        let off = |n: f64| {
            if n == 0.0 {
                0.0
            } else {
                (aspect - x / n).abs()
            }
        };
        (x, round(x / aspect, &off))
    };
    (x as u32, y as u32)
}

/// Working memory of [`optimize_image`]: decoding, the `f32` RGBA buffer of `resize` with
/// `source width x result height`, and the 16-bit RGBA result.
fn optimize_work(content: &[u8], max_width: f64, max_height: f64) -> Result<u64, String> {
    let (decode, decoder) = open(content)?;
    let size = decoder.dimensions();
    let (mw, mh) = thumbnail_box(size, max_width, max_height);
    let (w, h) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
    let ratio = (mw / w).min(mh / h).min(1.0);
    let rows = (h * ratio).ceil();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let resize = (w * rows * 16.0 + (w * ratio).ceil() * rows * 8.0) as u64;
    decode.check(resize)
}

/// `thumbnail` (LANCZOS, ratio kept, never enlarged), then saved again (JPEG quality 85); the result is used only
/// when it is smaller (`None` = the original contents). A JPEG result from an image with alpha is composited onto a
/// white background before it is reduced. EXIF is not copied, so its orientation is applied to the resulting
/// pixels; upstream copies EXIF, and `strip_exif_data` rotates it when the file is saved (DEV-35).
fn optimize_image(
    content: &[u8],
    format: ImageFormat,
    max_width: f64,
    max_height: f64,
) -> Result<Option<Vec<u8>>, String> {
    let bad = |e: image::ImageError| format!("cannot identify image file ({e})");
    let (_, mut decoder) = open(content)?;
    let orientation = decoder.orientation().map_err(bad)?;
    let img = DynamicImage::from_decoder(decoder).map_err(bad)?;
    let size = img.dimensions();
    let (w, h) = thumbnail_size(size, max_width, max_height);
    let filter = image::imageops::FilterType::Lanczos3;
    let mut img = if format == ImageFormat::Jpeg && img.color().has_alpha() {
        let pixel = |x, y| on_white(img.get_pixel(x, y));
        DynamicImage::ImageRgb8(image::imageops::resize(&View { size, pixel }, w, h, filter))
    } else if (w, h) != size {
        img.resize_exact(w, h, filter)
    } else {
        img
    };
    img.apply_orientation(orientation);
    let mut out = Vec::new();
    match format {
        ImageFormat::Jpeg => {
            let rgb = DynamicImage::ImageRgb8(img.into_rgb8());
            let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85);
            rgb.write_with_encoder(enc).map_err(|e| e.to_string())?;
        }
        f => img
            .write_to(&mut std::io::Cursor::new(&mut out), f)
            .map_err(|e| e.to_string())?,
    }
    Ok((out.len() < content.len()).then_some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// JPEG `w`x`h` (gray RGB), optionally with an APP1 EXIF that holds only Orientation (`0x0112`).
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

    /// Patch the height/width in the SOF0 segment (`FFC0 len p h h w w`) like the reviewer's test file (`mkjpeg.py`).
    fn patch_sof(mut b: Vec<u8>, w: u16, h: u16) -> Vec<u8> {
        let i = b.windows(2).position(|x| x == [0xFF, 0xC0]).unwrap();
        b[i + 5..i + 7].copy_from_slice(&h.to_be_bytes());
        b[i + 7..i + 9].copy_from_slice(&w.to_be_bytes());
        b
    }

    fn strip(content: &[u8]) -> FrappeResult<Option<Vec<u8>>> {
        strip_exif_data(content)
    }

    fn dims(b: &[u8]) -> (u32, u32) {
        let img = image::load_from_memory(b).unwrap();
        (img.width(), img.height())
    }

    #[test]
    fn exif_orientation_applied_then_dropped() {
        let src = jpeg(8, 4, Some(6));
        let out = strip(&src).unwrap().unwrap();
        assert_ne!(out, src);
        assert_eq!(dims(&out), (4, 8));
        let mut dec = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(&out)).unwrap();
        assert!(dec.exif_metadata().unwrap().is_none_or(|x| x.is_empty()));
        // Without EXIF: the same bytes.
        let plain = jpeg(8, 4, None);
        assert_eq!(strip(&plain).unwrap(), None);
    }

    /// Review G2 C-1: a 13500x13500 header (182,250,000 pixels) is rejected with `DecompressionBombError` and PIL's
    /// text before the pixels are decoded (without allocating w*h*3), with or without EXIF; 65535x65535 too.
    #[test]
    fn decompression_bomb_rejected_before_decode() {
        for src in [
            patch_sof(jpeg(16, 16, Some(6)), 13500, 13500),
            patch_sof(jpeg(16, 16, None), 13500, 13500),
            patch_sof(jpeg(16, 16, Some(1)), 65535, 65535),
        ] {
            let t = std::time::Instant::now();
            let err = strip(&src).unwrap_err();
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
        let err = strip(&patch_sof(jpeg(16, 16, None), 13500, 13500)).unwrap_err();
        assert_eq!(
            err.message,
            "Image size (182250000 pixels) exceeds limit of 178956970 pixels, could be decompression bomb DOS \
             attack."
        );
        // Exactly at the limit (13377x13378 = 178,957,506 > limit; 13377x13377 = 178,944,129 <= limit): only the header
        // is read for contents without EXIF, so they pass as is.
        let ok = patch_sof(jpeg(16, 16, None), 13377, 13377);
        assert_eq!(strip(&ok).unwrap(), None);
        assert_eq!(
            strip(&patch_sof(jpeg(16, 16, None), 13377, 13378))
                .unwrap_err()
                .exc,
            ExcType::DecompressionBombError
        );
        // optimize_image: `Image.open` inside the try -> a message for msgprint "Failed to optimize image: ...".
        let e = optimize_image(
            &patch_sof(jpeg(16, 16, None), 13500, 13500),
            ImageFormat::Jpeg,
            1024.0,
            768.0,
        )
        .unwrap_err();
        assert!(e.starts_with("Image size (182250000 pixels)"), "{e}");
    }

    /// PNG CRC-32 (ISO-HDLC) for test chunks.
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

    /// PNG `w`x`h`, bit depth 16 RGB, only up to the header (IHDR, eXIf when not empty, empty IDAT, IEND): enough for
    /// `open`.
    fn png16_header(w: u32, h: u32, exif: &[u8]) -> Vec<u8> {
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
        if !exif.is_empty() {
            chunk(b"eXIf", exif);
        }
        chunk(b"IDAT", &[]);
        chunk(b"IEND", &[]);
        out
    }

    /// PNG from `img` (the crate's encoder) with `extra` chunks (`(kind, data)`) inserted after IHDR (byte 33).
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

    /// Contents of an `eXIf` chunk (big-endian TIFF, Orientation 6) like the test file of review G3 B-5.
    const EXIF_O6: &[u8] = b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";

    /// Review G3 B-5: a 16-bit grayscale PNG with EXIF (PIL `I;16`, also with `tRNS`) fails with
    /// `OSError: cannot write mode I;16 as JPEG` like `JpegImagePlugin._save` (checked with Pillow 13.0.0 in the oracle
    /// container); without EXIF the contents are returned as is. A 16-bit RGB/LA PNG and an 8-bit gray PNG with EXIF
    /// still become JPEG.
    #[test]
    fn png_gray16_with_exif_oserror_like_pil() {
        let gray16 = image::DynamicImage::ImageLuma16(image::ImageBuffer::from_fn(8, 8, |x, y| {
            image::Luma([u16::try_from(x * 8000 + y * 500).unwrap()])
        }));
        for extra in [
            &[(&b"eXIf"[..], EXIF_O6)][..],
            &[(&b"eXIf"[..], EXIF_O6), (&b"tRNS"[..], &[0u8, 0][..])][..],
        ] {
            let src = png_with(&gray16, extra);
            assert_eq!(pil_mode_not_jpeg_writable(&src), Some("I;16"));
            let err = strip(&src).unwrap_err();
            assert_eq!(err.exc, ExcType::OSError);
            assert_eq!(err.message, "cannot write mode I;16 as JPEG");
        }
        let plain = png_with(&gray16, &[]);
        assert_eq!(strip(&plain).unwrap(), None);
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
            let out = strip(&src).unwrap().unwrap();
            assert_eq!(&out[..2], b"\xFF\xD8", "{:?}", img.color());
        }
        // Not a PNG, or a truncated IHDR: not the concern of this check.
        assert_eq!(pil_mode_not_jpeg_writable(b"\x89PNG\r\n\x1a\n\0\0"), None);
        assert_eq!(pil_mode_not_jpeg_writable(&jpeg(4, 4, Some(6))), None);
    }

    /// The memory estimate is checked before the pixels are decoded. Contents without EXIF are not decoded, so their
    /// size is free up to PIL's threshold; contents with EXIF are rejected when the decode buffer exceeds
    /// `IMAGE_WORK_BYTES`. Every baseline JPEG that PIL opens fits (three bytes per pixel at PIL's threshold =
    /// 536,870,910 bytes).
    #[test]
    fn working_memory_limited_before_decode() {
        let png = |w, h, exif: bool| png16_header(w, h, if exif { EXIF_O6 } else { &[] });
        // 16-bit RGB: six bytes per pixel, plus six rows. 9456 x 9462 x 6 = 536,836,032, and 9457 x 9463 x 6 =
        // 536,949,546.
        assert_eq!(
            strip_work(&png(9456, 9456, true)).unwrap(),
            Some(536_836_032)
        );
        let err = strip_work(&png(9457, 9457, true)).unwrap_err();
        assert_eq!(err.exc, ExcType::ValidationError);
        assert_eq!(
            err.message,
            "Image is too large to process: it needs 513 MB of memory, the limit is 512 MB"
        );
        assert_eq!(strip_work(&png(9457, 9457, false)).unwrap(), None);
        // A JPEG exactly at PIL's threshold.
        let big = patch_sof(jpeg(16, 16, Some(6)), 13377, 13377);
        assert_eq!(strip_work(&big).unwrap(), Some(13377 * 13377 * 3));
        // Above PIL's pixel threshold: PIL's error, not this limit.
        for exif in [false, true] {
            let err = strip_work(&png(13500, 13500, exif)).unwrap_err();
            assert_eq!(err.exc, ExcType::DecompressionBombError);
        }
    }

    /// The coefficients of all components (two bytes per sample) are held while the scans are read: progressive JPEG,
    /// and baseline with its components in separate scans.
    #[test]
    fn jpeg_coefficients_are_counted() {
        let bytes = |b: &[u8]| jpeg_coefficient_bytes(b, (16, 16));
        let base = jpeg(16, 16, Some(6));
        assert_eq!(bytes(&base), 0);
        let find = |marker| base.windows(2).position(|x| x == [0xFF, marker]).unwrap();
        let (sof, sos) = (find(0xC0), find(0xDA));
        let mut prog = base.clone();
        prog[sof + 1] = 0xC2;
        // The crate's encoder writes three 1x1 components: 3 samples per pixel.
        assert_eq!(bytes(&prog), 256 * 6);
        // 4:2:0 (Y 2x2, Cb and Cr 1x1): 1.5 samples per pixel.
        prog[sof + 11] = 0x22;
        assert_eq!(bytes(&prog), 256 * 3);
        // Baseline with one of three components in its first scan.
        let mut split = base.clone();
        split.splice(sos + 2..sos + 14, [0, 8, 1, 1, 0, 0, 63, 0]);
        assert_eq!(bytes(&split), 256 * 6);
        assert_eq!(strip_work(&split).unwrap(), Some(256 * 9));
        // An arrangement that the decoder may read in another way: the worst estimate, rounded up to 32x32 blocks.
        let worst = 32 * 32 * 8;
        for stray in [
            &b"xx"[..],
            b"\xFF\x00",
            b"\xFF\x01",
            b"\xFF\xD0",
            b"\xFF\xD8",
            b"\xFF\xE0\x00\x06JFIF",
        ] {
            let mut odd = base.clone();
            odd.splice(2..2, stray.iter().copied());
            // Long enough for a "segment" of any two-byte length after its marker.
            odd.resize(odd.len() + 0x1_0000, 0);
            assert_eq!(bytes(&odd), worst, "{stray:?}");
        }
        assert_eq!(bytes(b"\xFF\xD8\xFF"), worst);
        // 13000x13000 baseline fits, progressive and separate scans do not.
        assert!(strip_work(&patch_sof(base, 13000, 13000)).is_ok());
        let mut prog = patch_sof(split.clone(), 13000, 13000);
        prog[sof + 1] = 0xC2;
        for big in [prog, patch_sof(split, 13000, 13000)] {
            assert_eq!(strip_work(&big).unwrap_err().exc, ExcType::ValidationError);
        }
    }

    /// A GIF frame may be larger than its canvas, and the decoder allocates a buffer as large as that frame.
    #[test]
    fn gif_frames_are_counted() {
        let work = |b: &[u8]| open(b).map(|o| o.0.pixels).map_err(String::from).unwrap();
        let mut gif = Vec::new();
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(300, 200, |x, y| {
            image::Rgb([(x % 251) as u8, (y % 199) as u8, 7])
        }))
        .write_to(&mut std::io::Cursor::new(&mut gif), ImageFormat::Gif)
        .unwrap();
        assert_eq!(work(&gif), 300 * 200 * (4 + 5));
        gif[6..10].copy_from_slice(&[1, 0, 1, 0]);
        assert_eq!(work(&gif), 4 + 300 * 200 * 5);
        assert!(optimize_image(&gif, ImageFormat::Gif, 1024.0, 768.0).is_ok());
        // A global palette of four colours and an extension before the frame. An estimate above the limit is rejected
        // before decoding.
        let mut big = b"GIF89a\x01\0\x01\0\x81\0\0".to_vec();
        big.extend([9; 12]);
        big.extend(b"!\xFF\x0BNETSCAPE2.0\x03\x01\0\0\0,\0\0\0\0");
        big.extend([11_000u16.to_le_bytes(), 9_800u16.to_le_bytes()].concat());
        big.extend(b"\0\x02\0");
        let first = gif_first(&big).unwrap();
        assert_eq!(gif_size(&big, first), Some((11_000, 9_800)));
        let e = optimize_work(&big, 1024.0, 768.0).unwrap_err();
        assert!(e.starts_with("Image is too large to process"), "{e}");
    }

    fn riff_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let len = u32::try_from(data.len()).unwrap().to_le_bytes();
        let pad = &[0][..data.len() % 2];
        [&kind[..], &len, data, pad].concat()
    }

    /// Lossy WebP 16x16 with EXIF; the size in the bitstream is replaced with `bits`. With `frame` it holds one
    /// animation frame of that size, and with `alpha` an `ALPH` chunk precedes that frame.
    fn webp(canvas: u32, bits: u16, frame: Option<u32>, alpha: bool) -> Vec<u8> {
        let chunk = riff_chunk;
        let side = |n: u32| (n - 1).to_le_bytes()[..3].to_vec();
        let mut vp8 = b"p\x01\0\x9D\x01*\x10\0\x10\0\x01@&%\x94\x02t\x01@\0\0\xFE\xFC7\x81W\xF7\xD4\xE8>+\xE0\0\0".to_vec();
        vp8[6..8].copy_from_slice(&bits.to_le_bytes());
        vp8[8..10].copy_from_slice(&bits.to_le_bytes());
        let mut image = chunk(b"VP8 ", &vp8);
        if alpha {
            image = [chunk(b"ALPH", &[0; 257]), image].concat();
        }
        let mut flags = if alpha { 0x18 } else { 0x08 };
        if let Some(n) = frame {
            flags |= 0x02;
            let anmf = [vec![0; 6], side(n), side(n), vec![0; 4], image].concat();
            image = [chunk(b"ANIM", &[0; 6]), chunk(b"ANMF", &anmf)].concat();
        }
        let vp8x = [vec![flags, 0, 0, 0], side(canvas), side(canvas)].concat();
        let body = [chunk(b"VP8X", &vp8x), image, chunk(b"EXIF", EXIF_O6)].concat();
        chunk(b"RIFF", &[&b"WEBP"[..], &body].concat())
    }

    /// A WebP whose bitstream size differs from the file header is rejected before decoding (libwebp rejects it when
    /// opened too); an equal one is decoded, with canvas and animation frame included in the estimate.
    #[test]
    fn webp_frames_matched_before_decode() {
        for (src, work) in [
            (webp(16, 16, None, false), 256 * 9),
            (webp(16, 16, None, true), 256 * 12),
            (webp(16, 16, Some(16), false), 256 * 14),
            (webp(16, 16, Some(16), true), 256 * 17),
            (webp(64, 16, Some(16), false), 64 * 64 * 14),
        ] {
            assert_eq!(strip_work(&src).unwrap(), Some(work));
            assert!(strip(&src).unwrap().is_some());
        }
        for src in [
            webp(1, 16_383, None, false),
            webp(16, 16_383, None, true),
            webp(16, 16_383, Some(16), false),
            webp(16, 16_383, Some(16), true),
            webp(32, 32, Some(16), false),
        ] {
            let e = strip_work(&src).unwrap_err();
            assert_eq!(e.exc, ExcType::UnidentifiedImageError);
        }
    }

    /// Lossless WebP 16x16 with EXIF whose image chunk is extended by `extra` bytes (the decoder does not read them).
    fn webp_lossless(extra: usize) -> Vec<u8> {
        let mut plain = Vec::new();
        DynamicImage::ImageRgba8(image::RgbaImage::from_fn(16, 16, |x, y| {
            image::Rgba([(x * 16) as u8, (y * 16) as u8, 9, 200])
        }))
        .write_to(&mut std::io::Cursor::new(&mut plain), ImageFormat::WebP)
        .unwrap();
        assert_eq!(&plain[12..16], b"VP8L");
        let len = u32::from_le_bytes(plain[16..20].try_into().unwrap()) as usize;
        let mut image = plain[20..20 + len].to_vec();
        image.resize(len + extra, 0);
        let vp8x = riff_chunk(b"VP8X", &[0x18, 0, 0, 0, 15, 0, 0, 15, 0, 0]);
        let (image, exif) = (riff_chunk(b"VP8L", &image), riff_chunk(b"EXIF", EXIF_O6));
        riff_chunk(b"RIFF", &[&b"WEBP"[..], &vp8x, &image, &exif].concat())
    }

    /// The tables of the lossless decoder are estimated from the length of its bitstream. That estimate only increases
    /// the reservation, at most to the whole budget, and never rejects an image.
    #[test]
    fn webp_tables_reserve_budget() {
        let base = 16 * 16 * 12;
        let small = strip_work(&webp_lossless(0)).unwrap().unwrap();
        assert!((base..base + 100_000).contains(&small), "{small}");
        let with = |extra| strip_work(&webp_lossless(extra)).unwrap();
        assert_eq!(with(10_000), Some(small + 10_000 * WEBP_TABLE_RATIO));
        // More than the budget: the whole budget, and the image is still processed.
        let big = webp_lossless(4 * 1024 * 1024);
        assert_eq!(strip_work(&big).unwrap(), Some(IMAGE_WORK_BYTES));
        assert!(strip(&big).unwrap().is_some());
        // Compressed alpha is included, raw alpha is not.
        let mut alpha = webp(16, 16, None, true);
        let at = alpha.windows(4).position(|w| w == b"ALPH").unwrap();
        assert_eq!(strip_work(&alpha).unwrap(), Some(base));
        alpha[at + 8] = 1;
        assert_eq!(
            strip_work(&alpha).unwrap(),
            Some(base + 257 * WEBP_TABLE_RATIO)
        );
        let huge = Work {
            pixels: IMAGE_WORK_BYTES,
            tables: u64::MAX,
        };
        assert_eq!(huge.check(0), Ok(IMAGE_WORK_BYTES));
        assert!(huge.check(1).is_err());
    }

    /// A chunk whose length runs past the end of the contents is rejected when opened, before anything allocates that
    /// much memory; also one inside an animation frame. Leftover bytes after the RIFF are not read.
    #[test]
    fn webp_chunk_past_content_rejected() {
        for mut src in [webp(16, 16, None, false), webp(16, 16, Some(16), true)] {
            src.extend(b"sisa sesudah akhir RIFF");
            assert!(open(&src).is_ok());
            for kind in [b"EXIF", b"VP8 "] {
                let mut long = src.clone();
                let at = long.windows(4).position(|w| w == kind).unwrap();
                long[at + 4..at + 8].copy_from_slice(&0x0100_0000u32.to_le_bytes());
                assert!(open(&long).is_err());
            }
        }
        // The second chunk inside the frame.
        let mut inner = webp(16, 16, Some(16), true);
        let frame = inner.windows(4).position(|w| w == b"VP8 ").unwrap();
        inner[frame..frame + 4].copy_from_slice(b"ICCP");
        assert!(open(&inner).is_ok());
        inner[frame + 4..frame + 8].copy_from_slice(&0x0100_0000u32.to_le_bytes());
        assert!(open(&inner).is_err());
    }

    /// JPEG with EXIF and `n` pieces of an extended XMP that is never complete.
    fn jpeg_xmp(n: usize) -> Vec<u8> {
        let mut part = b"\xFF\xE1\x00\x4Dhttp://ns.adobe.com/xmp/extension/\0".to_vec();
        part.extend([b'0'; 32]);
        part.extend([0, 0, 0, 1, 0, 0, 0, 0]);
        let mut out = jpeg(16, 16, Some(6));
        out.splice(2..2, part.repeat(n));
        out
    }

    /// Metadata pieces that are walked repeatedly are counted before the decoder reads the header.
    #[test]
    fn jpeg_xmp_segments_are_limited() {
        assert!(strip(&jpeg_xmp(500)).unwrap().is_some());
        let many = jpeg_xmp(7_100);
        assert!(jpeg_xmp_steps(&many) > JPEG_XMP_STEPS);
        let err = strip_work(&many).unwrap_err();
        assert_eq!(err.exc, ExcType::ValidationError);
        assert_eq!(err.message, METADATA_MESSAGE);
        assert_eq!(
            optimize_work(&many, 1024.0, 768.0).unwrap_err(),
            METADATA_MESSAGE
        );
        // Markers outside the pieces are counted too, the bytes `FF 00` and `FF FF` are not.
        let one = jpeg_xmp(1);
        let more = [&one[..], &[0xFF, 0xD0].repeat(10), &[0xFF, 0].repeat(9)].concat();
        assert_eq!(jpeg_xmp_steps(&more), jpeg_xmp_steps(&one) + 10);
        assert_eq!(jpeg_xmp_steps(&jpeg(16, 16, Some(6))), 0);
    }

    /// The row buffer and ICC profile of PNG are part of the estimate, and a profile that expands far beyond its file
    /// is ignored.
    #[test]
    fn png_rows_and_profile_are_counted() {
        let work = |b: &[u8]| open(b).map(|o| o.0.pixels).map_err(String::from).unwrap();
        assert_eq!(work(&png16_header(1_000, 4, &[])), 6_000 * (4 + 4));
        assert_eq!(work(&png16_header(1_000, 40, &[])), 6_000 * (40 + 6));
        // zlib stream of a black image: `side` rows of length `side + 1`.
        let zlib = |side: u32| {
            let img = DynamicImage::ImageLuma8(image::GrayImage::new(side, side));
            let png = png_with(&img, &[]);
            let (mut at, mut out) = (8, b"icc\0\0".to_vec());
            while at < png.len() {
                let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
                if &png[at + 4..at + 8] == b"IDAT" {
                    out.extend(&png[at + 8..at + 8 + len]);
                }
                at += 12 + len;
            }
            out
        };
        let img = DynamicImage::ImageLuma8(image::GrayImage::new(8, 8));
        let fits = png_with(&img, &[(b"iCCP", &zlib(500))]);
        assert_eq!(work(&fits), 8 * (8 + 6) + 500 * 501);
        let large = png_with(&img, &[(b"iCCP", &zlib(4_000))]);
        assert!(large.len() < 100_000);
        assert_eq!(work(&large), 8 * (8 + 6));
        assert_eq!(open(&large).ok().unwrap().1.icc_profile().unwrap(), None);
    }

    /// `optimize_work`: the `resize` buffer (16 bytes x source width x result height) is counted too.
    #[test]
    fn resize_memory_is_counted() {
        let photo = patch_sof(jpeg(16, 16, None), 8000, 6000);
        let work = optimize_work(&photo, 1024.0, 768.0).unwrap();
        assert_eq!(work, 8000 * 6000 * 3 + 8000 * 768 * 16 + 1024 * 768 * 8);
        // Threshold with the default box for a square image, and with a large box (DEV-35).
        let fits = |w, h, side: (f64, f64)| {
            optimize_work(&patch_sof(jpeg(16, 16, None), w, h), side.0, side.1).is_ok()
        };
        let small = (1024.0, 768.0);
        assert!(fits(11_400, 11_400, small) && !fits(11_500, 11_500, small));
        let large = (4000.0, 4000.0);
        assert!(fits(6_900, 5_175, large) && !fits(7_000, 5_250, large));
        // A box of 0.8 times the source for the same image exceeds the limit.
        let e = optimize_work(&photo, 1e9, 1e9).unwrap_err();
        assert!(e.starts_with("Image is too large to process"), "{e}");
    }

    /// The result size equals PIL's `Image.thumbnail` after `optimize_image` has computed the box (numbers from PIL).
    #[test]
    fn thumbnail_size_like_pil() {
        for (size, want) in [
            ((4032, 3024), (1024, 768)),
            ((3024, 4032), (576, 768)),
            ((1500, 1000), (1024, 683)),
            ((333, 777), (266, 621)),
            ((1601, 1067), (1024, 682)),
            ((150, 150), (150, 150)),
            ((5000, 3), (1024, 1)),
            ((3, 5000), (1, 768)),
            ((1919, 1081), (1024, 577)),
            ((1283, 967), (1019, 768)),
            ((251, 249), (200, 198)),
            // Closest ratio, not normal rounding: 149.498 becomes 150, and 667.5 becomes 667.
            ((2322, 339), (1024, 150)),
            ((2225, 2560), (667, 768)),
        ] {
            assert_eq!(thumbnail_size(size, 1024.0, 768.0), want, "{size:?}");
        }
        assert_eq!(thumbnail_size((2999, 1999), 640.5, 480.7), (640, 427));
    }

    /// Noise that does not shrink in PNG, so that the reduced result is always smaller than its source.
    fn noise(x: u32, y: u32) -> u8 {
        let n = (x * 7_919 + y * 104_729).wrapping_mul(2_654_435_761);
        ((n ^ n >> 15).wrapping_mul(2_246_822_519) >> 24) as u8
    }

    /// The `optimize` result is upright: the orientation is applied after the image is reduced, with the box computed
    /// before the rotation.
    #[test]
    fn optimize_applies_orientation() {
        // The left half is red; rotated 90 degrees clockwise it becomes the top half.
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(800, 400, |x, y| {
            let noise = noise(x, y) % 32;
            let (red, blue) = if x < 400 { (220, 0) } else { (0, 220) };
            image::Rgb([red + noise, noise, blue + noise])
        }));
        let src = png_with(&img, &[(b"eXIf", EXIF_O6)]);
        for format in [ImageFormat::Jpeg, ImageFormat::Png] {
            let out = optimize_image(&src, format, 1024.0, 768.0)
                .unwrap()
                .unwrap();
            let out = image::load_from_memory(&out).unwrap().to_rgb8();
            assert_eq!(out.dimensions(), (320, 640));
            let (top, bottom) = (out.get_pixel(160, 20), out.get_pixel(160, 620));
            assert!(top[0] > 200 && top[2] < 60, "{format:?} {top:?}");
            assert!(bottom[2] > 200 && bottom[0] < 60, "{format:?} {bottom:?}");
        }
    }

    /// A JPEG result from an image with alpha has a white background, not the colour hidden under its transparency.
    #[test]
    fn optimize_alpha_jpeg_gets_white_background() {
        let img = DynamicImage::ImageRgba8(image::RgbaImage::from_fn(400, 300, |x, y| {
            image::Rgba([noise(x, y), 0, 0, if x < 200 { 0 } else { 255 }])
        }));
        let src = png_with(&img, &[]);
        let out = optimize_image(&src, ImageFormat::Jpeg, 1024.0, 768.0);
        let out = image::load_from_memory(&out.unwrap().unwrap()).unwrap();
        assert_eq!(out.dimensions(), (320, 240));
        assert_eq!(out.to_rgb8().get_pixel(40, 120), &image::Rgb([255; 3]));
    }

    /// A GIF with many frames is used as is; one with a single frame is reduced.
    #[tokio::test]
    async fn optimize_animated_gif_keeps_original_content() {
        let _alone = ALONE.lock().await;
        let gif = |frames: u32| {
            let mut out = Vec::new();
            let mut enc = image::codecs::gif::GifEncoder::new(&mut out);
            for n in 0..frames {
                let frame = image::RgbaImage::from_fn(400, 300, |x, y| {
                    image::Rgba([noise(x, y + n), noise(y, x), 7, 255])
                });
                enc.encode_frame(image::Frame::new(frame)).unwrap();
            }
            drop(enc);
            Arc::new(out)
        };
        let run = |src| optimize(src, "image/gif", 1024.0, 768.0);
        assert_eq!(run(gif(2)).await.unwrap(), Ok(None));
        let one = run(gif(1)).await.unwrap().unwrap().unwrap();
        assert_eq!(dims(&one), (320, 240));
        assert!(!gif_animated(&jpeg(8, 4, None)));
    }

    /// The result through [`View`] equals the two-buffer way byte for byte: `apply_orientation`, composite onto white,
    /// `to_rgb8`, then encode.
    #[test]
    fn view_matches_full_copy() {
        let mut seed = 7u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            u16::try_from(seed >> 16).unwrap()
        };
        let (w, h) = (19, 11);
        let raw: Vec<u16> = (0..w * h * 4).map(|_| next()).collect();
        let rgba16 = DynamicImage::ImageRgba16(image::ImageBuffer::from_raw(w, h, raw).unwrap());
        let kinds = [
            DynamicImage::ImageLuma8(rgba16.to_luma8()),
            DynamicImage::ImageLumaA8(rgba16.to_luma_alpha8()),
            DynamicImage::ImageLumaA16(rgba16.to_luma_alpha16()),
            DynamicImage::ImageRgb8(rgba16.to_rgb8()),
            DynamicImage::ImageRgb16(rgba16.to_rgb16()),
            DynamicImage::ImageRgba8(rgba16.to_rgba8()),
            rgba16,
        ];
        for img in &kinds {
            for o in 1..=8u8 {
                let mut exif = EXIF_O6.to_vec();
                exif[19] = o;
                let got = strip(&png_with(img, &[(b"eXIf", &exif)])).unwrap().unwrap();
                let mut full = img.clone();
                full.apply_orientation(Orientation::from_exif(o).unwrap());
                let rgb = match full {
                    DynamicImage::ImageLuma8(_) => full,
                    full if full.color().has_alpha() => {
                        let rgba = full.to_rgba8();
                        DynamicImage::ImageRgb8(image::RgbImage::from_fn(
                            rgba.width(),
                            rgba.height(),
                            |x, y| on_white(*rgba.get_pixel(x, y)),
                        ))
                    }
                    full => DynamicImage::ImageRgb8(full.to_rgb8()),
                };
                let mut want = Vec::new();
                rgb.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
                    &mut want, 75,
                ))
                .unwrap();
                assert!(got == want, "{:?} orientation {o}", img.color());
            }
        }
    }

    /// Tests that hold the whole budget run one after another.
    static ALONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    /// A request that waits longer than [`IMAGE_WAIT`] gets 503 on both paths, not the original contents, and the
    /// budget does not leak.
    #[tokio::test(start_paused = true)]
    async fn queued_too_long_rejected_503() {
        let _alone = ALONE.lock().await;
        let all = mib(IMAGE_WORK_BYTES) as usize;
        let src = Arc::new(jpeg(8, 4, Some(6)));
        let held = reserve(IMAGE_WORK_BYTES).await.unwrap();
        let start = tokio::time::Instant::now();
        let strip = strip_exif(Arc::clone(&src)).await.map(drop);
        let waited = start.elapsed();
        assert!((IMAGE_WAIT..IMAGE_WAIT * 2).contains(&waited), "{waited:?}");
        let optimized = optimize(Arc::clone(&src), "image/jpeg", 1024.0, 768.0).await;
        for e in [strip.unwrap_err(), optimized.unwrap_err()] {
            assert_eq!(e.exc, ExcType::ServiceUnavailableError);
            assert_eq!(e.http_status_code(), 503);
        }
        assert_eq!(IMAGE_MEMORY.available_permits(), 0);
        drop(held);
        assert_eq!(IMAGE_MEMORY.available_permits(), all);
        assert!(strip_exif(src).await.unwrap().is_some());
        assert_eq!(IMAGE_MEMORY.available_permits(), all);
        assert!(IMAGE_WAIT * 2 < karat_db::ACQUIRE_TIMEOUT);
    }

    /// Run `work` while the whole budget is held; once it waits, the clock is moved forward by [`IMAGE_WAIT`].
    async fn starved<T>(work: impl Future<Output = T>) -> T {
        let held = reserve(IMAGE_WORK_BYTES).await.unwrap();
        let clock = async {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            tokio::time::pause();
            tokio::time::advance(IMAGE_WAIT).await;
            tokio::time::resume();
        };
        let (out, ()) = tokio::join!(work, clock);
        drop(held);
        out
    }

    /// A timeout fails the upload and `optimize_file`: there is neither a new File nor a new file on disk, and the old
    /// file is not changed.
    ///
    /// ```sh
    /// KARAT_TEST_SITES=$PWD/var/sites-<db> cargo test -p karat-doc --lib queued_too_long
    /// ```
    #[tokio::test]
    async fn queued_too_long_does_not_save_file() {
        use crate::DocState;
        use karat_core::Value;
        let Ok(sites) = std::env::var("KARAT_TEST_SITES") else {
            eprintln!("KARAT_TEST_SITES is not set, skipped");
            return;
        };
        let _alone = ALONE.lock().await;
        let site = karat_db::Sites::new(sites)
            .get("karat.localhost")
            .await
            .unwrap();
        let ss = karat_db::singles::get_detached(&site, "System Settings")
            .await
            .unwrap();
        let head = karat_core::RequestHead::for_test("POST", "/api/method/x", &[]);
        let clock = Arc::new(karat_core::SystemClock);
        let mut ctx = karat_core::Ctx::new(site, head, clock, ss);
        ctx.set_user("Administrator", Some("System User".into()));
        // Site files in a temporary directory.
        let root = std::env::temp_dir().join(format!("karat-uji-antre-{}", std::process::id()));
        let dir = root.join("karat.localhost/private/files");
        std::fs::create_dir_all(&dir).unwrap();
        let var = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../var");
        ctx.ext.insert(Arc::new(karat_http::ServerPaths {
            apps: karat_core::AppFiles::new(var.join("apps")),
            assets: var.join("assets").into(),
            sites: root.clone(),
        }));
        let stored = || -> Vec<Vec<u8>> {
            let files = std::fs::read_dir(&dir).unwrap();
            files
                .map(|f| std::fs::read(f.unwrap().path()).unwrap())
                .collect()
        };
        const NAME: &str = "karat-uji-antre.jpg";
        let count =
            "SELECT COUNT(*) AS `n` FROM `tabFile` WHERE `file_name` LIKE 'karat-uji-antre%'";
        let values = || {
            [
                ("file_name", Value::from(NAME)),
                ("is_private", Value::Int(1)),
            ]
            .map(|(k, v)| (k.to_owned(), v))
            .into_iter()
            .collect()
        };
        let photo = jpeg(1500, 1000, Some(6));

        let mut st = DocState::from_values(&mut ctx, "File", values())
            .await
            .unwrap();
        st.flags.file.content = Some(super::super::FileContent::Bytes(photo.clone()));
        let e = starved(crate::lifecycle::save(&mut ctx, &mut st))
            .await
            .unwrap_err();
        assert_eq!(e.exc, ExcType::ServiceUnavailableError);
        let rows = karat_db::sql(&mut ctx.db, count, &[]).await.unwrap();
        assert_eq!(rows[0]["n"], Value::Int(0));
        assert!(stored().is_empty());

        let mut st = DocState::from_values(&mut ctx, "File", values())
            .await
            .unwrap();
        st.flags.file.content = Some(super::super::FileContent::Bytes(photo.clone()));
        crate::lifecycle::save(&mut ctx, &mut st).await.unwrap();
        let before = stored();
        assert!(before.len() == 1 && before[0] != photo);

        // A file with EXIF that is already on disk and is newly referenced by an Attach Image field: its document fails
        // too.
        let public = root.join("karat.localhost/public/files");
        std::fs::create_dir_all(&public).unwrap();
        std::fs::write(public.join("karat-uji-antre-lama.jpg"), &photo).unwrap();
        let user = [
            ("name", "karat-uji-antre"),
            ("user_image", "/files/karat-uji-antre-lama.jpg"),
        ]
        .map(|(k, v)| (k.to_owned(), Value::from(v)));
        let user = DocState::from_values(&mut ctx, "User", user.into_iter().collect())
            .await
            .unwrap();
        let attach = super::super::attach::attach_files_to_document(&mut ctx, &user);
        let e = starved(attach).await.unwrap_err();
        assert_eq!(e.exc, ExcType::ServiceUnavailableError);
        let rows = karat_db::sql(&mut ctx.db, count, &[]).await.unwrap();
        assert_eq!(rows[0]["n"], Value::Int(1));

        let hash = st.doc.get("content_hash").cloned();
        let run = super::super::ops::optimize_file(&mut ctx, &mut st, serde_json::Map::new());
        let e = starved(run).await.unwrap_err();
        assert_eq!(e.exc, ExcType::ServiceUnavailableError);
        assert_eq!(
            (stored(), st.doc.get("content_hash").cloned()),
            (before.clone(), hash)
        );
        super::super::ops::optimize_file(&mut ctx, &mut st, serde_json::Map::new())
            .await
            .unwrap();
        assert_ne!(stored(), before);

        ctx.db.rollback_and_chain().await.unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Two images that together exceed the budget are processed in turn, and the budget returns after completion as
    /// well as after a decode error. Contents without EXIF do not wait.
    #[tokio::test]
    async fn memory_budget_takes_turns() {
        let _alone = ALONE.lock().await;
        let all = mib(IMAGE_WORK_BYTES) as usize;
        let src = Arc::new(jpeg(8, 4, Some(6)));
        // The first image holds the whole budget; the second one waits, the one without EXIF does not.
        let first = reserve(IMAGE_WORK_BYTES).await.unwrap();
        let second = tokio::spawn(strip_exif(Arc::clone(&src)));
        let optimized = tokio::spawn(async {
            optimize(Arc::new(jpeg(8, 4, None)), "image/jpeg", 1024.0, 768.0).await
        });
        assert_eq!(strip_exif(Arc::new(jpeg(8, 4, None))).await.unwrap(), None);
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!second.is_finished() && !optimized.is_finished());
        drop(first);
        assert_eq!(dims(&second.await.unwrap().unwrap().unwrap()), (4, 8));
        optimized.await.unwrap().unwrap().unwrap();
        assert_eq!(IMAGE_MEMORY.available_permits(), all);
        // Intact header, empty pixel data: the error comes from decoding, after the budget is reserved.
        let broken = Arc::new(png16_header(64, 64, EXIF_O6));
        assert!(strip_work(&broken).unwrap().is_some());
        let err = strip_exif(Arc::clone(&broken)).await.unwrap_err();
        assert_eq!(err.exc, ExcType::UnidentifiedImageError);
        assert!(
            optimize(broken, "image/png", 1024.0, 768.0)
                .await
                .unwrap()
                .is_err()
        );
        assert_eq!(IMAGE_MEMORY.available_permits(), all);
    }

    /// Review G2 C-4: a PNG/WebP named `.jpg` (the format is recognised from the contents like `Image.open`) without
    /// EXIF is returned byte for byte; contents that are not an image give `UnidentifiedImageError`.
    #[test]
    fn format_from_content_not_name() {
        let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            8,
            8,
            image::Rgba([1, 2, 3, 128]),
        ));
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        assert_eq!(strip(&png).unwrap(), None);
        let mut webp = Vec::new();
        img.write_to(
            &mut std::io::Cursor::new(&mut webp),
            image::ImageFormat::WebP,
        )
        .unwrap();
        assert_eq!(strip(&webp).unwrap(), None);
        for junk in [&b"bukan gambar\n"[..], b"", b"\xFF\xD8\xFF"] {
            let err = strip(junk).unwrap_err();
            assert_eq!(err.exc, ExcType::UnidentifiedImageError, "{junk:?}");
            assert_eq!(err.exc.parent(), Some(ExcType::OSError));
            assert!(err.message.starts_with("cannot identify image file"));
        }
    }

    #[test]
    fn alpha_composited_onto_white() {
        assert_eq!(on_white(image::Rgba([0, 0, 0, 0])).0, [255, 255, 255]);
        assert_eq!(on_white(image::Rgba([0, 0, 0, 255])).0, [0, 0, 0]);
        assert_eq!(on_white(image::Rgba([10, 20, 30, 128])).0, [132, 137, 142]);
    }
}
