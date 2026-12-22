//! Finder file icons (NSWorkspace) as 32x32 RGBA pixels.
use objc2::rc::Retained;
use objc2::AllocAnyThread;
use objc2_app_kit::{NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace, NSGraphicsContext, NSImage, NSWorkspace};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

pub const SIZE: usize = 32;

/// `name`: a real path (real=true) or a file name used only for its type (real=false).
pub fn load(name: &str, dir: bool, real: bool) -> Option<(usize, Vec<u8>)> {
    let ws = NSWorkspace::sharedWorkspace();
    #[allow(deprecated)]
    let img: Retained<NSImage> = if real {
        ws.iconForFile(&NSString::from_str(name))
    } else if dir {
        ws.iconForFileType(&NSString::from_str("public.folder"))
    } else {
        let ext = name.rsplit_once('.').map(|x| x.1).unwrap_or("");
        ws.iconForFileType(&NSString::from_str(ext))
    };
    let n = SIZE as isize;
    unsafe {
        let rep = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), n, n, 8, 4, true, false, NSDeviceRGBColorSpace, n * 4, 32)?;
        let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&ctx));
        img.drawInRect_fromRect_operation_fraction(
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(SIZE as f64, SIZE as f64)),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0)),
            NSCompositingOperation::SourceOver, 1.0);
        ctx.flushGraphics();
        NSGraphicsContext::restoreGraphicsState_class();
        let p = rep.bitmapData();
        if p.is_null() { return None; }
        let mut buf = std::slice::from_raw_parts(p, SIZE * SIZE * 4).to_vec();
        for px in buf.chunks_exact_mut(4) { // premultiplied -> straight alpha
            let a = px[3] as u32;
            if a > 0 && a < 255 { for c in &mut px[..3] { *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8; } }
        }
        Some((SIZE, buf))
    }
}
