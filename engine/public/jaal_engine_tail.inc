  // 1.21. Capture the viewport of a live leased tab. The callback receives
  // {"png": "<base64>"} on success.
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
  // Width is zero for text only, or 480 or 640 for an optional WebP.
  // The reply contains {text, x, y} and optional borrowed WebP bytes.
  // Unknown documents are denied.
  jaal_status (*rewind_read_page)(jaal_handle tab, const char* expected_url,
                                 uint32_t width, jaal_rewind_reply reply,
                                 void* user_data);
