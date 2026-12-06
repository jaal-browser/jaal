//! Installed browser icons for setup. Icons load in the background and are
//! cached per browser. Setup shows an initial while loading or for missing apps.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use gpui::RenderImage;

/// The size asked of the shell, in pixels: sharp at 26 DIPs up to 2x.
#[cfg(any(target_os = "windows", target_os = "macos"))]
const SIZE: i32 = 64;

/// A loaded icon: `Some` image, or `None` once known to be missing.
type Slot = Option<Arc<RenderImage>>;

fn cache() -> &'static Mutex<HashMap<String, Slot>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Slot>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The icon for `browser`, if it has loaded. The first call for a browser
/// starts loading it in the background; `on_loaded` runs on that thread
/// once it is in, so the caller can redraw.
pub fn icon(browser: &str, on_loaded: impl FnOnce() + Send + 'static) -> Option<Arc<RenderImage>> {
    {
        let mut icons = cache().lock().ok()?;
        if let Some(slot) = icons.get(browser) {
            return slot.clone();
        }
        // None until it loads, and for good when it can't.
        icons.insert(browser.to_string(), None);
    }
    let id = browser.to_string();
    let _ = std::thread::Builder::new()
        .name("jaal-setup-icon".into())
        .spawn(move || {
            let image = load_browser(&id).and_then(|(width, height, bgra)| {
                let buffer = image::RgbaImage::from_raw(width, height, bgra)?;
                Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
            });
            crate::log(&format!(
                "ui: setup icon for {id}: {}",
                if image.is_some() {
                    "the app's own"
                } else {
                    "not installed, a tile"
                }
            ));
            if let Ok(mut icons) = cache().lock() {
                icons.insert(id, image);
            }
            on_loaded();
        });
    None
}

/// The program each browser id runs as, as App Paths names it, and a part
/// of its install folder that tells it apart: Helium also installs a
/// `chrome.exe`, and App Paths may name it for Chrome.
pub fn exe_name(browser: &str) -> Option<(&'static str, &'static str)> {
    Some(match browser {
        "chrome" => ("chrome.exe", r"Google\Chrome\"),
        "chrome_beta" => ("chrome.exe", r"Google\Chrome Beta\"),
        "chrome_dev" => ("chrome.exe", r"Google\Chrome Dev\"),
        "chrome_canary" => ("chrome.exe", r"Google\Chrome SxS\"),
        "helium" => ("chrome.exe", r"\Helium\"),
        "edge" => ("msedge.exe", r"Microsoft\Edge\"),
        "brave" => ("brave.exe", r"BraveSoftware\"),
        "vivaldi" => ("vivaldi.exe", r"Vivaldi\"),
        "opera" => ("opera.exe", r"Opera\"),
        "opera_gx" => ("opera.exe", r"Opera GX\"),
        "firefox" => ("firefox.exe", r"Mozilla Firefox\"),
        "zen" => ("zen.exe", r"Zen"),
        _ => return None,
    })
}

/// Store apps the shell knows by their app ID instead of an exe.
pub fn app_id(browser: &str) -> Option<&'static str> {
    match browser {
        // Get-StartApps lists Arc as TheBrowserCompany.Arc_ttt1ap7aakyb4!Arc.
        "arc" => Some("TheBrowserCompany.Arc_ttt1ap7aakyb4!Arc"),
        _ => None,
    }
}

/// What to hand the shell for `browser`'s icon, when it is installed.
#[cfg(not(target_os = "macos"))]
fn shell_item(browser: &str) -> Option<String> {
    if let Some((exe, folder)) = exe_name(browser) {
        let found =
            installed_as(app_paths(exe), folder).filter(|path| std::path::Path::new(path).exists());
        if found.is_some() {
            return found;
        }
    }
    app_id(browser).map(|id| format!("shell:AppsFolder\\{id}"))
}

/// The App Paths entry that is this browser's own install.
#[cfg(any(not(target_os = "macos"), test))]
fn installed_as(paths: Vec<String>, folder: &str) -> Option<String> {
    let folder = folder.to_lowercase();
    paths
        .into_iter()
        .find(|path| path.to_lowercase().contains(&folder))
}

#[cfg(target_os = "macos")]
pub(super) fn bundle_id(browser: &str) -> Option<&'static str> {
    Some(match browser {
        "chrome" => "com.google.Chrome",
        "chrome_beta" => "com.google.Chrome.beta",
        "chrome_dev" => "com.google.Chrome.dev",
        "chrome_canary" => "com.google.Chrome.canary",
        "arc" => "company.thebrowser.Browser",
        "edge" => "com.microsoft.edgemac",
        "brave" => "com.brave.Browser",
        "vivaldi" => "com.vivaldi.Vivaldi",
        "opera" => "com.operasoftware.Opera",
        "opera_gx" => "com.operasoftware.OperaGX",
        "helium" => "net.imput.helium",
        "firefox" => "org.mozilla.firefox",
        "zen" => "app.zen-browser.zen",
        "safari" | "safari-export" => "com.apple.Safari",
        _ => return None,
    })
}

#[cfg(target_os = "macos")]
fn shell_item(browser: &str) -> Option<String> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::NSString;

    let bundle = NSString::from_str(bundle_id(browser)?);
    let url = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&bundle)?;
    Some(url.path()?.to_string())
}

fn load_browser(browser: &str) -> Option<(u32, u32, Vec<u8>)> {
    let load = || shell_item(browser).and_then(|path| load(&path).ok());
    #[cfg(target_os = "macos")]
    return objc2::rc::autoreleasepool(|_| load());
    #[cfg(not(target_os = "macos"))]
    load()
}

/// Premultiplied BGRA, as the shell's bitmaps hold it, to the straight
/// BGRA GPUI draws (shell::render_image keeps images as BGRA).
pub fn unpremultiply_bgra(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let alpha = pixel[3] as u32;
        if alpha == 0 {
            pixel[0] = 0;
            pixel[1] = 0;
            pixel[2] = 0;
        } else if alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((*channel as u32 * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// The full paths App Paths gives for `exe`, per user first.
#[cfg(target_os = "windows")]
pub fn app_paths(exe: &str) -> Vec<String> {
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
    };
    let key = wide(&format!(
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{exe}"
    ));
    let mut paths = Vec::new();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut buffer = [0u16; 1024];
        let mut size = (buffer.len() * 2) as u32;
        // SAFETY: `buffer` holds `size` bytes; a null value name reads the
        // key's default value.
        let status = unsafe {
            RegGetValueW(
                root,
                key.as_ptr(),
                std::ptr::null(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if status == 0 {
            let length = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
            let path = String::from_utf16_lossy(&buffer[..length]);
            paths.push(path.trim_matches('"').to_string());
        }
    }
    paths
}

#[cfg(not(target_os = "windows"))]
pub fn app_paths(_: &str) -> Vec<String> {
    Vec::new()
}

/// The shell's picture of `item` at [`SIZE`]: width, height and straight
/// BGRA pixels, top row first.
#[cfg(target_os = "windows")]
fn load(item: &str) -> Result<(u32, u32, Vec<u8>), String> {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::SIZE as WinSize;
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC,
        GetDIBits, GetObjectW, HBITMAP, ReleaseDC,
    };
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize,
    };
    use windows_sys::Win32::UI::Shell::SHCreateItemFromParsingName;
    use windows_sys::core::GUID;

    // IShellItemImageFactory: IUnknown's three methods, then GetImage.
    #[repr(C)]
    struct FactoryVtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_image: unsafe extern "system" fn(*mut c_void, WinSize, i32, *mut HBITMAP) -> i32,
    }
    const IID_ISHELLITEMIMAGEFACTORY: GUID =
        GUID::from_u128(0xbcc18b79_ba16_442f_80c4_8a59c30c463b);
    // SIIGBF_BIGGERSIZEOK | SIIGBF_ICONONLY: the app's icon, never a
    // thumbnail of the file.
    const FLAGS: i32 = 0x1 | 0x4;

    // SAFETY: COM on this thread, released below; the factory pointer is
    // used only while held, through its own vtable.
    unsafe {
        let initialized = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let result = (|| {
            let mut factory: *mut c_void = std::ptr::null_mut();
            let path = wide(item);
            let status = SHCreateItemFromParsingName(
                path.as_ptr(),
                std::ptr::null_mut(),
                &IID_ISHELLITEMIMAGEFACTORY,
                &mut factory,
            );
            if status < 0 || factory.is_null() {
                return Err(format!("no shell item for {item} ({status:#x})"));
            }
            let vtbl = &**(factory as *mut *const FactoryVtbl);
            let mut bitmap: HBITMAP = std::ptr::null_mut();
            let status =
                (vtbl.get_image)(factory, WinSize { cx: SIZE, cy: SIZE }, FLAGS, &mut bitmap);
            (vtbl.release)(factory);
            if status < 0 || bitmap.is_null() {
                return Err(format!("no icon for {item} ({status:#x})"));
            }
            let mut info: BITMAP = std::mem::zeroed();
            GetObjectW(
                bitmap,
                std::mem::size_of::<BITMAP>() as i32,
                (&mut info as *mut BITMAP).cast(),
            );
            let (width, height) = (info.bmWidth.max(0) as u32, info.bmHeight.unsigned_abs());
            let mut header: BITMAPINFO = std::mem::zeroed();
            header.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negative: rows top first.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut pixels = vec![0u8; (width * height * 4) as usize];
            let screen = GetDC(std::ptr::null_mut());
            let rows = GetDIBits(
                screen,
                bitmap,
                0,
                height,
                pixels.as_mut_ptr().cast(),
                &mut header,
                DIB_RGB_COLORS,
            );
            ReleaseDC(std::ptr::null_mut(), screen);
            DeleteObject(bitmap);
            if rows == 0 || width == 0 {
                return Err(format!("could not read {item}'s icon"));
            }
            unpremultiply_bgra(&mut pixels);
            Ok((width, height, pixels))
        })();
        if initialized {
            CoUninitialize();
        }
        result
    }
}

#[cfg(target_os = "macos")]
fn load(item: &str) -> Result<(u32, u32, Vec<u8>), String> {
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
    use objc2_foundation::{NSDictionary, NSFileManager, NSSize, NSString};

    let path = NSString::from_str(item);
    if !NSFileManager::defaultManager().fileExistsAtPath(&path) {
        return Err(format!("no installed app at {item}"));
    }
    // Adapted from Ardia native_ui.rs. NSImage handles the system's icon
    // representations. Decode the resulting PNG to straight BGRA for GPUI.
    let no_icon = || format!("could not read {item}'s icon");
    let icon = NSWorkspace::sharedWorkspace().iconForFile(&path);
    icon.setSize(NSSize::new(f64::from(SIZE), f64::from(SIZE)));
    let tiff = icon.TIFFRepresentation().ok_or_else(no_icon)?;
    let bitmap = NSBitmapImageRep::imageRepWithData(&tiff).ok_or_else(no_icon)?;
    // SAFETY: the PNG encoder accepts an empty dictionary of options.
    let png = unsafe {
        bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }
    .ok_or_else(no_icon)?;
    let icon = image::load_from_memory_with_format(&png.to_vec(), image::ImageFormat::Png)
        .map_err(|error| error.to_string())?
        .thumbnail(SIZE as u32, SIZE as u32)
        .into_rgba8();
    let (width, height) = icon.dimensions();
    let mut pixels = icon.into_raw();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok((width, height, pixels))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn load(item: &str) -> Result<(u32, u32, Vec<u8>), String> {
    Err(format!("no shell icons here for {item}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplied_pixels_come_out_straight() {
        // Opaque, half-covered, and empty pixels.
        let mut pixels = vec![10, 20, 30, 255, 50, 25, 0, 128, 9, 9, 9, 0];
        unpremultiply_bgra(&mut pixels);
        assert_eq!(&pixels[..4], &[10, 20, 30, 255]);
        assert_eq!(&pixels[4..8], &[100, 50, 0, 128]);
        assert_eq!(&pixels[8..], &[0, 0, 0, 0]);
    }

    #[test]
    fn chromes_icon_never_comes_from_heliums_chrome_exe() {
        let paths = vec![
            r"C:\Users\me\AppData\Local\imput\Helium\Application\chrome.exe".to_string(),
            r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string(),
        ];
        let (_, chrome) = exe_name("chrome").unwrap();
        let (_, helium) = exe_name("helium").unwrap();
        assert_eq!(installed_as(paths.clone(), chrome).unwrap(), paths[1]);
        assert_eq!(installed_as(paths.clone(), helium).unwrap(), paths[0]);
        assert_eq!(installed_as(vec![paths[0].clone()], chrome), None);
    }

    #[test]
    fn a_browser_that_isnt_installed_has_no_icon_to_load() {
        assert_eq!(exe_name("dia"), None);
        assert_eq!(shell_item("dia"), None);
        assert!(load("C:\\nowhere\\not-a-browser.exe").is_err());
    }

    #[test]
    fn an_unknown_browser_falls_back_to_the_tile() {
        let (sender, receiver) = std::sync::mpsc::channel();
        assert!(icon("not-a-browser", move || sender.send(()).unwrap()).is_none());
        receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        assert!(icon("not-a-browser", || {}).is_none(), "known missing");
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn a_system_program_gives_its_icon() {
        // Not a browser, but always installed: proves the shell path end to end.
        let (width, height, pixels) = load("C:\\Windows\\explorer.exe").unwrap();
        assert!(width >= 32 && height >= 32, "{width}x{height}");
        assert!(
            pixels.as_chunks::<4>().0.iter().any(|p| p[3] == 255),
            "some pixel is opaque"
        );
        assert!(
            pixels.as_chunks::<4>().0.iter().any(|p| p[3] == 0),
            "the corners are clear"
        );
    }
}
