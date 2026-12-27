use super::{CStr, Engine, Error, Window, c_char, c_void, check, sys};

type Reply = Box<dyn FnOnce(Result<Window, Error>)>;

#[derive(serde::Deserialize)]
struct Opened {
    window: Handle,
}

#[derive(serde::Deserialize)]
struct Handle {
    slot: u32,
    generation: u32,
}

impl Engine {
    pub fn abi_minor(&self) -> u32 {
        self.api().map_or(0, |api| api.abi_minor)
    }

    pub fn open_agent_window(
        &self,
        reply: impl FnOnce(Result<Window, Error>) + 'static,
    ) -> Result<(), Error> {
        let api = self.api()?;
        if api.abi_minor < 25 {
            return Err(Error::Unsupported);
        }
        let open = api.open_agent_window.ok_or(Error::Unsupported)?;
        let reply: Reply = Box::new(reply);
        let context = Box::into_raw(Box::new(reply));
        // SAFETY: an accepted call passes this context to the callback once
        // on the UI thread. A rejected call never invokes the callback.
        let result = check(unsafe { open(Some(on_reply), context.cast()) });
        if result.is_err() {
            // SAFETY: a rejected call leaves ownership with the caller.
            unsafe { drop(Box::from_raw(context)) };
        }
        result
    }
}

/// Sub-profiles: one agent task's own cookies and storage inside a window's
/// profile, deleted with its last window.
impl Engine {
    pub fn open_sub_profile(&self, from: Window) -> Result<Window, Error> {
        let open = self.sub_profile_api()?.sub_profile_open;
        let mut out = sys::jaal_handle::default();
        // SAFETY: out is a valid pointer for the call.
        check(unsafe { open.ok_or(Error::Unsupported)?(from.0, &mut out) })?;
        Ok(Window(out))
    }

    pub fn close_sub_profile(&self, window: Window) -> Result<(), Error> {
        let close = self.sub_profile_api()?.sub_profile_close;
        // SAFETY: the call takes the handle by value.
        check(unsafe { close.ok_or(Error::Unsupported)?(window.0) })
    }

    fn sub_profile_api(&self) -> Result<&sys::jaal_engine_api, Error> {
        // An older engine's table ends before these entries.
        let api = self.api()?;
        if api.abi_minor < 30 {
            return Err(Error::Unsupported);
        }
        Ok(api)
    }
}

unsafe extern "C" fn on_reply(context: *mut c_void, status: sys::jaal_status, json: *const c_char) {
    // SAFETY: the accepted call transfers its context back exactly once.
    let reply = unsafe { Box::from_raw(context.cast::<Reply>()) };
    let window = check(status).and_then(|()| {
        if json.is_null() {
            return Err(Error::Internal);
        }
        // SAFETY: the callback borrows the engine's NUL-terminated JSON.
        let opened: Opened = serde_json::from_slice(unsafe { CStr::from_ptr(json) }.to_bytes())
            .map_err(|_| Error::Internal)?;
        Ok(Window(sys::jaal_handle {
            slot: opened.window.slot,
            generation: opened.window.generation,
        }))
    });
    reply(window);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Backend, PhantomData};

    #[test]
    fn agent_window_requires_abi_25_and_returns_the_dedicated_handle() {
        unsafe extern "C" fn open(
            reply: sys::jaal_browser_reply,
            context: *mut c_void,
        ) -> sys::jaal_status {
            // SAFETY: the wrapper passes a live callback and context.
            unsafe {
                reply.unwrap()(
                    context,
                    sys::jaal_status::JAAL_OK,
                    c"{\"window\":{\"slot\":8,\"generation\":3}}".as_ptr(),
                );
            }
            sys::jaal_status::JAAL_OK
        }

        let mut table = sys::jaal_engine_api {
            abi_minor: 24,
            open_agent_window: Some(open),
            ..Default::default()
        };
        let engine = |table| Engine {
            backend: Backend::Real(Box::leak(Box::new(table))),
            ui_thread_only: PhantomData,
        };
        assert_eq!(
            engine(table).open_agent_window(|_| panic!("old ABI returned a window")),
            Err(Error::Unsupported)
        );

        table.abi_minor = 25;
        let result = std::rc::Rc::new(std::cell::Cell::new(None));
        let reply = result.clone();
        engine(table)
            .open_agent_window(move |opened| reply.set(Some(opened)))
            .unwrap();
        assert_eq!(
            result.take(),
            Some(Ok(Window(sys::jaal_handle {
                slot: 8,
                generation: 3
            }))),
        );
    }
}
