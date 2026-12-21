//! topbar flyouts: the music card's cover. The player's media session hands it over as a picture (JPEG, PNG);
//! `update` reads and decodes it on the media worker thread, with WIC, into a square of the card's size (the middle of
//! the picture, rounded corners) and takes its tint; the card blends it in on every paint.

use super::*;
use std::sync::Arc;
use std::sync::atomic::AtomicI32;
use windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties as Props;

/// The cover's side on the card and its corner radius, logical px.
pub(super) const ART: i32 = 64;
const ART_R: i32 = 10;

struct Cover {
    key: String,         // the track it belongs to (quick::Media::art_key)
    bytes: Arc<Vec<u8>>, // the picture as the player gave it: decoded again for another size
    px: Vec<u32>,        // premultiplied BGRA, `size` x `size`; empty: the player gave none
    size: i32,
    tint: Option<u32>,
}

static COVER: Mutex<Option<Cover>> = Mutex::new(None);
static LOADING: Mutex<String> = Mutex::new(String::new()); // the track whose cover is being read
static RESIZING: AtomicBool = AtomicBool::new(false);
static WANT_PX: AtomicI32 = AtomicI32::new(96); // the cover's side in screen px: set by the painter (SCALE is its thread's)
static CARD_HWND: AtomicIsize = AtomicIsize::new(0); // the flyout that shows the card, to draw again once a cover is in

thread_local! {
    // the cover as a bitmap for blending: its track, its size, the bitmap and its pixels
    static BMP: RefCell<Option<(String, i32, HBITMAP, *mut u32)>> = const { RefCell::new(None) };
}

/// The track `key` (app, title, artist, album) was read with its properties: a new track's cover is read and decoded
/// here, on the media worker thread; the same track keeps the cover it has.
pub(crate) fn update(key: &str, props: &Props) {
    if COVER.lock().unwrap().as_ref().is_some_and(|c| c.key == key) {
        return;
    }
    {
        let mut l = LOADING.lock().unwrap();
        if *l == key {
            return; // another read of the same track is at it
        }
        *l = key.to_string();
    }
    let bytes = Arc::new(thumbnail(props).unwrap_or_default());
    let size = WANT_PX.load(Relaxed);
    let (px, tint) = decode(&bytes, size).unwrap_or_default();
    *COVER.lock().unwrap() = Some(Cover { key: key.to_string(), bytes, px, size, tint });
    LOADING.lock().unwrap().clear();
    repaint_card();
}

/// The picture's bytes, read in parts: some players do not say its size up front.
fn thumbnail(p: &Props) -> Option<Vec<u8>> {
    use windows::Storage::Streams::{DataReader, InputStreamOptions};
    let s = p.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let r = DataReader::CreateDataReader(&s).ok()?;
    r.SetInputStreamOptions(InputStreamOptions::Partial).ok()?;
    let mut out = Vec::new();
    loop {
        let got = r.LoadAsync(1 << 16).ok()?.join().ok()?;
        if got == 0 {
            break;
        }
        let mut part = vec![0u8; got as usize];
        r.ReadBytes(&mut part).ok()?;
        out.extend_from_slice(&part);
        if out.len() > 16 << 20 {
            return None; // not a cover
        }
    }
    (!out.is_empty()).then_some(out)
}

/// `bytes` decoded to a `size` x `size` square of premultiplied BGRA (the middle of a picture that is not square), its
/// tint, and its corners rounded.
fn decode(bytes: &[u8], size: i32) -> Option<(Vec<u32>, Option<u32>)> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
    if bytes.is_empty() || size <= 0 {
        return None;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = windows::Win32::UI::Shell::SHCreateMemStream(Some(bytes))?;
        let dec = f.CreateDecoderFromStream(&stream, null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        let side = w.min(h);
        if side == 0 {
            return None;
        }
        let clip = f.CreateBitmapClipper().ok()?;
        let middle = WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 };
        clip.Initialize(&frame, &middle).ok()?;
        let n = size as u32;
        let scaler = f.CreateBitmapScaler().ok()?;
        if scaler.Initialize(&clip, n, n, WICBitmapInterpolationModeHighQualityCubic).is_err() {
            scaler.Initialize(&clip, n, n, WICBitmapInterpolationModeFant).ok()?;
        }
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut buf = vec![0u8; n as usize * n as usize * 4];
        conv.CopyPixels(null(), n * 4, &mut buf).ok()?;
        let mut px: Vec<u32> = buf.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let tint = crate::player::tint_of(&px);
        crate::player::round_corners(&mut px, n as usize, ART_R as f32 * size as f32 / ART as f32);
        Some((px, tint))
    }
}

/// Draws the flyout with the card again (from any thread).
pub(crate) fn repaint_card() {
    let h = CARD_HWND.load(Relaxed) as HWND;
    if !h.is_null() {
        unsafe { InvalidateRect(h, null(), 0) };
    }
}

/// The flyout `hw` shows the card at `px` screen px a side: a cover decoded for another size (the DPI changed) is
/// decoded again, off this thread.
pub(super) fn showing(hw: HWND, px: i32) {
    CARD_HWND.store(hw as isize, Relaxed);
    WANT_PX.store(px, Relaxed);
    let again = COVER.lock().unwrap().as_ref().filter(|c| c.size != px && !c.bytes.is_empty()).map(|c| (c.key.clone(), c.bytes.clone()));
    if let Some((key, bytes)) = again {
        if RESIZING.swap(true, Relaxed) {
            return;
        }
        std::thread::spawn(move || {
            let (p, tint) = decode(&bytes, px).unwrap_or_default();
            if let Some(c) = COVER.lock().unwrap().as_mut().filter(|c| c.key == key) {
                (c.px, c.size, c.tint) = (p, px, tint);
            }
            RESIZING.store(false, Relaxed);
            repaint_card();
        });
    }
}

/// The tint of track `key`'s cover, once it is in.
pub(super) fn tint(key: &str) -> Option<u32> {
    COVER.lock().unwrap().as_ref().filter(|c| c.key == key).and_then(|c| c.tint)
}

/// Blends track `key`'s cover at (x, y) (screen px of `dc`); false when it has none (yet).
pub(super) unsafe fn draw(dc: HDC, x: i32, y: i32, key: &str) -> bool {
    let cur = BMP.with_borrow(|b| b.as_ref().map(|(k, s, ..)| (k.clone(), *s)));
    let size = COVER.lock().unwrap().as_ref().filter(|c| c.key == key && !c.px.is_empty()).map(|c| c.size);
    let Some(size) = size else { return false };
    if cur.as_ref() != Some(&(key.to_string(), size)) {
        // a new cover: its own bitmap
        free_bitmap();
        let Some((bmp, bits)) = dib(size) else { return false };
        let n = (size * size) as usize;
        if let Some(c) = COVER.lock().unwrap().as_ref().filter(|c| c.key == key && c.size == size && c.px.len() >= n) {
            std::ptr::copy_nonoverlapping(c.px.as_ptr(), bits, n);
        }
        BMP.set(Some((key.to_string(), size, bmp, bits)));
    }
    BMP.with_borrow(|b| {
        if let Some((_, s, bmp, bits)) = b {
            crate::paint::blend(dc, *bmp, *bits, *s, x, y, *s, *s, 0, 0);
        }
    });
    true
}

fn free_bitmap() {
    if let Some((_, _, bmp, _)) = BMP.take() {
        unsafe { DeleteObject(bmp) };
    }
}

/// A top-down 32-bit bitmap of `size` x `size` and its pixels.
unsafe fn dib(size: i32) -> Option<(HBITMAP, *mut u32)> {
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..zeroed() };
    let mut bits: *mut core::ffi::c_void = null_mut();
    let bmp = CreateDIBSection(null_mut(), &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    (!bmp.is_null() && !bits.is_null()).then_some((bmp, bits as *mut u32))
}
