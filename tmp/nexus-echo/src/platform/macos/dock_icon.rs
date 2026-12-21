//! Finder uses the bundle's ICNS. Pin the same artwork to the running
//! application even when Cargo or a test runner launches the Mach-O directly.
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSImage};
use objc2_foundation::NSData;

const LOGO: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/NexusEcho.png"
));

pub(crate) fn install(verify: bool) -> bool {
    let Some(main) = MainThreadMarker::new() else {
        return false;
    };
    let Some(icon) = NSImage::initWithData(main.alloc(), &NSData::with_bytes(LOGO)) else {
        return false;
    };
    if !icon.isValid() {
        return false;
    }
    let app = NSApplication::sharedApplication(main);
    // SAFETY: on the main thread, supplying a valid, non-null NSImage.
    unsafe { app.setApplicationIconImage(Some(&icon)) };
    if !verify {
        return true;
    }
    // AppKit may convert color profiles and re-encode TIFFs. Compare the
    // visible artwork on a normalized grid rather than the encoded bytes.
    app.applicationIconImage()
        .is_some_and(|actual| matches_logo(main, &icon, &actual) == Some(true))
}

fn matches_logo(main: MainThreadMarker, expected: &NSImage, actual: &NSImage) -> Option<bool> {
    use objc2_app_kit::{NSBitmapImageRep, NSColorSpace};
    let bitmap = |image: &NSImage| {
        NSBitmapImageRep::initWithData(main.alloc(), image.TIFFRepresentation().as_deref()?)
    };
    let original = bitmap(expected)?;
    let installed = bitmap(actual)?;
    let space = NSColorSpace::sRGBColorSpace();
    let sample = |image: &NSBitmapImageRep, x: isize, y: isize| {
        let c = image
            .colorAtX_y(image.pixelsWide() * x / 64, image.pixelsHigh() * y / 64)?
            .colorUsingColorSpace(&space)?;
        let alpha = c.alphaComponent();
        Some([
            c.redComponent() * alpha,
            c.greenComponent() * alpha,
            c.blueComponent() * alpha,
            alpha,
        ])
    };
    let mut delta = 0.;
    for y in (1..64).step_by(2) {
        for x in (1..64).step_by(2) {
            let a = sample(&original, x, y)?;
            let b = sample(&installed, x, y)?;
            delta += a
                .into_iter()
                .zip(b)
                .map(|(a, b)| (a - b).abs())
                .sum::<f64>();
        }
    }
    Some(delta / (32. * 32. * 4.) < 0.09)
}
