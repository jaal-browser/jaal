use super::{ABI_MAJOR, Backend, Engine, Error, PhantomData, sys};

impl Engine {
    /// Asks the engine for its call table.
    ///
    /// Returns [`Error::Unsupported`] when the engine's ABI major differs from
    /// [`ABI_MAJOR`].
    ///
    /// # Safety
    /// `get_api` must be the function the engine passed to `jaal_ui_main`, and
    /// this must run on the engine's UI thread.
    pub unsafe fn from_get_api(get_api: sys::jaal_engine_get_api_fn) -> Result<Self, Error> {
        let get_api = get_api.ok_or(Error::Invalid)?;
        let size = std::mem::size_of::<sys::jaal_engine_api>() as u32;
        // SAFETY: the engine guarantees get_api is callable on this thread.
        let api = unsafe { get_api(ABI_MAJOR, size) };
        if api.is_null() {
            return Err(Error::Unsupported);
        }
        // SAFETY: every ABI 1 table starts with the version header.
        let (table_size, major) = unsafe {
            (
                std::ptr::addr_of!((*api).struct_size).read() as usize,
                std::ptr::addr_of!((*api).abi_major).read(),
            )
        };
        let before_imports = std::mem::offset_of!(sys::jaal_engine_api, import_scan);
        let before_defaults = std::mem::offset_of!(sys::jaal_engine_api, set_default_search);
        let before_restored_tab = std::mem::offset_of!(sys::jaal_engine_api, tab_open_restored);
        let before_overlays = std::mem::offset_of!(sys::jaal_engine_api, window_attach_overlay);
        let before_browser_service =
            std::mem::offset_of!(sys::jaal_engine_api, browser_lease_start);
        let before_favicons = std::mem::offset_of!(sys::jaal_engine_api, tab_favicon_copy);
        let before_prefs = std::mem::offset_of!(sys::jaal_engine_api, get_pref);
        let before_composer = std::mem::offset_of!(sys::jaal_engine_api, window_refresh_composer);
        let before_autoplay = std::mem::offset_of!(sys::jaal_engine_api, get_site_autoplay);
        let before_browser_guard = std::mem::offset_of!(sys::jaal_engine_api, browser_screenshot);
        let before_rewind = std::mem::offset_of!(sys::jaal_engine_api, rewind_read_page);
        let before_history = std::mem::offset_of!(sys::jaal_engine_api, history_delete_url);
        let before_live_view =
            std::mem::offset_of!(sys::jaal_engine_api, browser_lease_set_overlay);
        let before_adblock = std::mem::offset_of!(sys::jaal_engine_api, adblock_get);
        let before_sub_profiles = std::mem::offset_of!(sys::jaal_engine_api, sub_profile_open);
        let before_fill_value = std::mem::offset_of!(sys::jaal_engine_api, vault_fill_value);
        let before_uploads = std::mem::offset_of!(sys::jaal_engine_api, browser_upload_supply);
        if major != ABI_MAJOR || table_size < before_imports {
            return Err(Error::Unsupported);
        }
        let api = if table_size >= size as usize {
            // SAFETY: all known fields are present and the table lives for the process.
            unsafe { &*api }
        } else {
            // Preserve the complete older prefix and leave new calls absent. Engine
            // handles share the resulting table for the lifetime of the process.
            let mut old = Box::<sys::jaal_engine_api>::default();
            let prefix = if table_size >= before_uploads {
                before_uploads
            } else if table_size >= before_sub_profiles {
                before_sub_profiles
            } else if table_size >= before_fill_value {
                before_fill_value
            } else if table_size >= before_adblock {
                before_adblock
            } else if table_size >= before_live_view {
                before_live_view
            } else if table_size >= before_history {
                before_history
            } else if table_size >= before_rewind {
                before_rewind
            } else if table_size >= before_browser_guard {
                before_browser_guard
            } else if table_size >= before_autoplay {
                before_autoplay
            } else if table_size >= before_composer {
                before_composer
            } else if table_size >= before_prefs {
                before_prefs
            } else if table_size >= before_favicons {
                before_favicons
            } else if table_size >= before_browser_service {
                before_browser_service
            } else if table_size >= before_overlays {
                before_overlays
            } else if table_size >= before_restored_tab {
                before_restored_tab
            } else if table_size >= before_defaults {
                before_defaults
            } else {
                before_imports
            };
            // SAFETY: both allocations contain the selected complete prefix.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    api.cast::<u8>(),
                    (&mut *old as *mut sys::jaal_engine_api).cast::<u8>(),
                    prefix,
                );
            }
            Box::leak(old)
        };
        Ok(Self {
            backend: Backend::Real(api),
            ui_thread_only: PhantomData,
        })
    }
}
