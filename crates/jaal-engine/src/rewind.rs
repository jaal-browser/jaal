use super::{CStr, CString, Engine, Error, Tab, c_char, c_void, check, sys};

#[derive(serde::Deserialize)]
pub struct RewindPage {
    pub document: String,
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub opener: Option<[u32; 2]>,
    #[serde(skip)]
    pub webp: Vec<u8>,
}

type Reply = Box<dyn FnOnce(Result<RewindPage, Error>)>;

impl Engine {
    pub fn rewind_capture_ceiling(&self) -> u32 {
        if self.api().is_ok_and(|api| api.abi_minor >= 28) {
            960
        } else {
            640
        }
    }

    pub fn rewind_read_page(
        &self,
        tab: Tab,
        url: &str,
        width: u32,
        reply: impl FnOnce(Result<RewindPage, Error>) + 'static,
    ) -> Result<(), Error> {
        let api = self.api()?;
        let read = api
            .rewind_read_page
            .filter(|_| api.abi_minor >= 22)
            .ok_or(Error::Unsupported)?;
        let url = CString::new(url).map_err(|_| Error::Invalid)?;
        let reply: Reply = Box::new(reply);
        let context = Box::into_raw(Box::new(reply));
        // SAFETY: the URL is borrowed for this call and the reply owns context.
        let result = check(unsafe {
            read(
                tab.raw(),
                url.as_ptr(),
                width,
                Some(on_reply),
                context.cast(),
            )
        });
        if result.is_err() {
            // SAFETY: an inline failure never invokes the callback.
            unsafe { drop(Box::from_raw(context)) };
        }
        result
    }
}

unsafe extern "C" fn on_reply(
    context: *mut c_void,
    status: sys::jaal_status,
    json: *const c_char,
    webp: *const u8,
    webp_size: u32,
) {
    // SAFETY: an accepted read returns this context exactly once.
    let reply = unsafe { Box::from_raw(context.cast::<Reply>()) };
    let page = check(status).and_then(|()| {
        if json.is_null() || (webp_size != 0 && webp.is_null()) {
            return Err(Error::Internal);
        }
        // SAFETY: the engine lends these buffers until the reply returns.
        let mut page: RewindPage =
            serde_json::from_slice(unsafe { CStr::from_ptr(json) }.to_bytes())
                .map_err(|_| Error::Internal)?;
        if webp_size != 0 {
            page.webp = unsafe { std::slice::from_raw_parts(webp, webp_size as usize) }.to_vec();
        }
        Ok(page)
    });
    reply(page);
}
