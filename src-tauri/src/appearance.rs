// Keeps the Dock icon in step with the system appearance on macOS.
//
// The bundle ships a light icon by default. Once the app is running, AppKit's
// `applicationIconImage` overrides the Dock tile, so switching to dark picks the
// dark artwork without rebuilding the bundle. Finder and Launchpad keep using
// the bundled `.icns`; macOS has no public API for changing those at runtime.

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::c_void;
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::{
        NSData, NSDistributedNotificationCenter, NSNotification, NSOperationQueue, NSString,
    };

    const LIGHT_ICON: &[u8] = include_bytes!("../assets/dock-light.png");
    const DARK_ICON: &[u8] = include_bytes!("../assets/dock-dark.png");
    const THEME_NOTIFICATION: &str = "AppleInterfaceThemeChangedNotification";

    pub fn init() {
        apply_current();
        observe_system_appearance();
    }

    fn is_dark(app: &NSApplication) -> bool {
        app.effectiveAppearance()
            .name()
            .to_string()
            .contains("Dark")
    }

    fn apply_current() {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(mtm);
        let dark = is_dark(&app);
        let bytes = if dark { DARK_ICON } else { LIGHT_ICON };

        unsafe {
            let data = NSData::dataWithBytes_length(bytes.as_ptr().cast::<c_void>(), bytes.len());
            if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
                app.setApplicationIconImage(Some(&image));
                app.dockTile().display();
            }
        }
    }

    fn observe_system_appearance() {
        unsafe {
            let center = NSDistributedNotificationCenter::defaultCenter();
            let name = NSString::from_str(THEME_NOTIFICATION);
            let queue = NSOperationQueue::mainQueue();
            let block = RcBlock::new(|_: NonNull<NSNotification>| {
                apply_current();
            });
            let token = center.addObserverForName_object_queue_usingBlock(
                Some(&name),
                None,
                Some(&queue),
                &block,
            );
            // The observer lives for the whole process; leaking the token keeps
            // the block registered without needing a teardown path.
            std::mem::forget(token);
        }
    }
}

#[cfg(target_os = "macos")]
pub fn init() {
    macos::init();
}

#[cfg(not(target_os = "macos"))]
pub fn init() {}
