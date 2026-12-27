  // 1.21. Capture the viewport of a live leased tab. The callback receives
  // {"png": "<base64>"} on success.
  // Background captures use the page surface and require no pending approval.
  // From 1.31 visible tabs also allow capture during approval unless a form
  // navigation or upload is held.
  jaal_status (*browser_screenshot)(jaal_handle tab, uint64_t epoch,
                                    jaal_browser_reply reply, void* user_data);
  // 1.21. Starts a lease with request interception. Only GPUI may resolve
  // the browser-issued request ID using the matching tab and epoch.
  jaal_status (*browser_lease_start_guarded)(jaal_handle tab, uint64_t* out_epoch);
  jaal_status (*browser_approval_resolve)(jaal_handle tab, uint64_t epoch,
                                         const char* request_id, uint8_t approve);
  // 1.21. Open a background tab and arm its lease before loading the target.
  jaal_status (*browser_open_leased)(jaal_handle window, const char* url,
                                     jaal_handle* out_tab, uint64_t* out_epoch);
  // 1.21. Pause agent input while preserving an existing approval request.
  jaal_status (*browser_lease_pause)(jaal_handle tab, uint64_t epoch);

  // 1.22. Read a privacy-cleared document matching the expected committed URL.
  // Width is zero for text only, or 480, 640 or 960 (since 1.28) for an
  // optional WebP.
  // The reply contains {text, x, y} and optional borrowed WebP bytes.
  // Unknown documents are denied.
  jaal_status (*rewind_read_page)(jaal_handle tab, const char* expected_url,
                                 uint32_t width, jaal_rewind_reply reply,
                                 void* user_data);

  // 1.24. The vault: agent sign-in. JSON shapes and statuses are in
  // docs/engine.md "The vault". The engine fills secrets into the page
  // itself; no call, reply or event carries a password, one-time code,
  // passkey or cookie. Private profiles answer JAAL_ERR_DENIED. Sizes work
  // as in extensions_list. list_accounts answers JAAL_ERR_CANCELLED while
  // the page's logins load, and list_logins until the profile's first load.
  jaal_status (*vault_list_accounts)(jaal_handle tab, uint64_t epoch,
                                     char* json, uint32_t json_size,
                                     uint32_t* out_size);
  jaal_status (*vault_list_logins)(jaal_handle window, char* json,
                                   uint32_t json_size, uint32_t* out_size);
  // Fills `account_id` and submits when `submit` is 1, after checking the
  // origin again. Replies {"status": "..."} and seals the tab.
  // JAAL_EVENT_VAULT_SEAL's `active` is 1 from a fill until the tab leaves
  // the filled document, then 0. JAAL_EVENT_VAULT_LOCKED: `window`'s profile
  // locked (Windows lock or vault_lock); fills answer "locked" until
  // vault_authenticate succeeds.
  jaal_status (*vault_fill)(jaal_handle tab, uint64_t epoch,
                            const char* account_id, uint8_t submit,
                            jaal_browser_reply reply, void* user_data);
  jaal_status (*vault_clear)(jaal_handle tab, uint64_t epoch);
  jaal_status (*vault_seal_state)(jaal_handle tab, uint8_t* out_sealed);
  // Windows Hello with `reason` (UTF-8). Replies {"ok": bool}; answers
  // JAAL_ERR_UNSUPPORTED when the system can't confirm the user.
  jaal_status (*vault_authenticate)(jaal_handle window, const char* reason,
                                    jaal_browser_reply reply, void* user_data);
  jaal_status (*vault_lock)(jaal_handle window);

  // 1.25. Opens a window in the dedicated "Jaal Agent" profile, creating the
  // profile on first use. The reply's JSON is {"window":{"slot":N,"generation":N}}.
  // The caller cannot choose the profile or a path.
  jaal_status (*open_agent_window)(jaal_browser_reply reply, void* user_data);

  // 1.26. Deletes every visit to url from the window profile's history.
  // JAAL_ERR_DENIED in a private profile or when policy forbids deleting.
  jaal_status (*history_delete_url)(jaal_handle window, const char* url);

  // 1.27. A null style hides the overlay. Changes are available during
  // pause. Resume invalidates the old epoch and all of its page references.
  jaal_status (*browser_lease_set_overlay)(jaal_handle tab, uint64_t epoch,
                                           const jaal_agent_overlay* style);
  jaal_status (*browser_lease_changes)(jaal_handle tab, uint64_t epoch,
                                       jaal_browser_reply reply, void* user_data);
  jaal_status (*browser_lease_resume)(jaal_handle tab, uint64_t epoch,
                                      uint64_t* out_epoch);

  // 1.29. The built-in uBlock Origin in `window`'s profile (a private
  // window's original profile). It's on by default. Turning it off unloads
  // it at once in every window of that profile; turning it on loads it again.
  jaal_status (*adblock_get)(jaal_handle window, uint8_t* out_enabled);
  jaal_status (*adblock_set)(jaal_handle window, uint8_t enabled);

  // 1.30. Fills the caller's UTF-8 `value` into the text field `ref` names
  // on the lease's page, password and code fields included, with no submit,
  // and seals the tab as vault_fill does. Replies {"status": "filled",
  // "stale_ref", "unsupported_target", "wrong_site", "locked" or "failed"},
  // never the value. JAAL_ERR_DENIED in a private profile.
  jaal_status (*vault_fill_value)(jaal_handle tab, uint64_t epoch,
                                  const char* ref, const char* value,
                                  jaal_browser_reply reply, void* user_data);

  // 1.30. Opens an unfocused window in a new sub-profile of `window`'s
  // profile: cookies and storage of its own, apart from the user's and every
  // other sub-profile's, with the profile's saved passwords. Leases and vault
  // fills work in its tabs. JAAL_ERR_DENIED from a private window.
  // sub_profile_close closes every window of `window`'s sub-profile without
  // asking its pages and deletes its data, as closing its last window does.
  jaal_status (*sub_profile_open)(jaal_handle window, jaal_handle* out_window);
  jaal_status (*sub_profile_close)(jaal_handle window);

  // 1.31. Gives the page the files the user chose for the held upload
  // `request_id`, from a JAAL_EVENT_BROWSER_APPROVAL of kind "upload".
  // `paths_json` is a JSON array of absolute UTF-8 paths: one, or up to 100
  // when the event's `upload.multiple` is true. Never pass a path an agent
  // named. Replies {"status": "supplied" or "missing_file"}; the request stays
  // held after "missing_file". JAAL_ERR_GONE when the page that asked is
  // gone. browser_approval_resolve with 0 cancels an
  // upload, and answers JAAL_ERR_INVALID to 1.
  jaal_status (*browser_upload_supply)(jaal_handle tab, uint64_t epoch,
                                       const char* request_id,
                                       const char* paths_json,
                                       jaal_browser_reply reply, void* user_data);
