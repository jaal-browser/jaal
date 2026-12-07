const SPRITE = `<svg width="0" height="0" style="position:absolute" aria-hidden="true">
  <defs>
    <linearGradient id="g-mail" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ff6b5b"/><stop offset="1" stop-color="#e8402f"/></linearGradient>
    <linearGradient id="g-muse" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#6a5cff"/><stop offset="1" stop-color="#1cb5e0"/></linearGradient>
    <clipPath id="front"><rect x="0" y="12" width="24" height="12"/></clipPath>
  </defs>
  <!-- Stand-in site icons. Simple shapes, not the real marks. -->
  <symbol id="f-gh" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#1f2328"/><rect x=".5" y=".5" width="15" height="15" rx="3.2" fill="none" stroke="#fff" stroke-opacity=".18"/><circle cx="8" cy="7.6" r="3.6" fill="none" stroke="#fff" stroke-width="1.4"/><path d="M6.6 11.2v1.8M9.4 11.2v1.8" stroke="#fff" stroke-width="1.3" stroke-linecap="round"/></symbol>
  <symbol id="f-vercel" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#000"/><path d="M8 4.2 12.2 11.6H3.8z" fill="#fff"/></symbol>
  <symbol id="f-mail" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="url(#g-mail)"/><path d="M3.5 5.5h9v5.5h-9z" fill="none" stroke="#fff" stroke-width="1.2" stroke-linejoin="round"/><path d="m3.7 5.8 4.3 3.3 4.3-3.3" fill="none" stroke="#fff" stroke-width="1.2" stroke-linejoin="round"/></symbol>
  <symbol id="f-canvas" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#d6402e"/><circle cx="8" cy="8" r="3.3" fill="none" stroke="#fff" stroke-width="1.4"/><circle cx="8" cy="2.9" r=".9" fill="#fff"/><circle cx="8" cy="13.1" r=".9" fill="#fff"/><circle cx="2.9" cy="8" r=".9" fill="#fff"/><circle cx="13.1" cy="8" r=".9" fill="#fff"/></symbol>
  <symbol id="f-cal" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#fff"/><rect x=".5" y=".5" width="15" height="15" rx="3.2" fill="none" stroke="#000" stroke-opacity=".12"/><path d="M0 3.6A3.6 3.6 0 0 1 3.6 0h8.8A3.6 3.6 0 0 1 16 3.6V5H0z" fill="#3b78e7"/><text x="8" y="13.3" text-anchor="middle" font-family="Segoe UI,sans-serif" font-size="7.4" font-weight="600" fill="#1c1c1e">6</text></symbol>
  <symbol id="f-claude" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#d97757"/><path d="M8 3.2v9.6M3.2 8h9.6M4.6 4.6l6.8 6.8M11.4 4.6l-6.8 6.8" stroke="#fff" stroke-width="1.4" stroke-linecap="round"/></symbol>
  <symbol id="f-codex" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#111"/><path d="m4.2 5.4 2.6 2.6-2.6 2.6M8.4 10.8h3.6" fill="none" stroke="#fff" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></symbol>
  <symbol id="f-grok" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#0b0b0b"/><path d="M11.6 3.6 4.4 12.4" stroke="#fff" stroke-width="1.6" stroke-linecap="round"/><circle cx="6.6" cy="6.4" r="2.2" fill="none" stroke="#fff" stroke-width="1.3"/></symbol>
  <symbol id="f-chitti" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#f0b429"/><path d="M4 9.6c0-2.6 1.8-4.6 4.2-4.6 1.6 0 2.8.9 3.4 2.2l1.6.4-1.5.9c0 2.6-2 4.3-4.4 4.3-1.9 0-3.3-1.3-3.3-3.2z" fill="#3b2600"/><circle cx="9.6" cy="7.4" r=".75" fill="#f0b429"/></symbol>
  <symbol id="f-muse" viewBox="0 0 16 16"><rect width="16" height="16" rx="8" fill="url(#g-muse)"/><path d="M4.6 10.8V5.6l3.4 3.6 3.4-3.6v5.2" fill="none" stroke="#fff" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></symbol>
  <symbol id="f-1p" viewBox="0 0 16 16"><circle cx="8" cy="8" r="8" fill="#1a6fd6"/><circle cx="8" cy="8" r="5.4" fill="none" stroke="#fff" stroke-width="1.2"/><rect x="7.1" y="4.6" width="1.8" height="6.8" rx=".9" fill="#fff"/></symbol>
  <symbol id="f-key" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#5b6270"/><circle cx="6" cy="9.6" r="2.2" fill="none" stroke="#fff" stroke-width="1.4"/><path d="M7.6 8 11.6 4M10.2 5.4l1.4 1.4" stroke="#fff" stroke-width="1.4" stroke-linecap="round"/></symbol>
  <symbol id="f-google" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#fff"/><rect x=".5" y=".5" width="15" height="15" rx="3.2" fill="none" stroke="#000" stroke-opacity=".12"/><path d="M11.8 7.4H8.1v1.6h2.1c-.3 1-1.1 1.6-2.1 1.6a2.6 2.6 0 0 1 0-5.2c.6 0 1.2.2 1.6.6l1.2-1.2A4.3 4.3 0 1 0 8.1 12.3c2.4 0 4-1.7 4-4.1 0-.3 0-.5-.3-.8z" fill="#4285f4"/></symbol>
  <symbol id="f-cf" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#f6821f"/><path d="M4 11h8.4a2 2 0 0 0-.4-3.9 3.2 3.2 0 0 0-6.1-.7A2.3 2.3 0 0 0 4 11z" fill="#fff"/></symbol>
  <symbol id="f-doc" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#fff"/><rect x=".5" y=".5" width="15" height="15" rx="3.2" fill="none" stroke="#000" stroke-opacity=".14"/><path d="M5 4.5h6M5 7h6M5 9.5h4" stroke="#1c1c1e" stroke-width="1.2" stroke-linecap="round"/></symbol>
  <symbol id="f-read" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#e9762b"/><path d="M8 5.2C7 4.4 5.6 4.1 4 4.3v6.8c1.6-.2 3 .1 4 .9 1-.8 2.4-1.1 4-.9V4.3c-1.6-.2-3 .1-4 .9z" fill="#fff"/></symbol>
  <symbol id="f-plane" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#1f8fe5"/><path d="M12.6 3.4 3.6 7.2l3.4 1.3 1.3 3.4zM7 8.5l2.4-2.4" fill="#fff" stroke="#fff" stroke-width=".8" stroke-linejoin="round"/></symbol>
  <symbol id="f-reddit" viewBox="0 0 16 16"><rect width="16" height="16" rx="8" fill="#ff4500"/><ellipse cx="8" cy="9.2" rx="4" ry="2.8" fill="#fff"/><circle cx="6.5" cy="9" r=".7" fill="#ff4500"/><circle cx="9.5" cy="9" r=".7" fill="#ff4500"/><circle cx="11" cy="4.6" r=".9" fill="#fff"/></symbol>
  <symbol id="f-yt" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#ff1f1f"/><path d="M6.4 5.2v5.6L11 8z" fill="#fff"/></symbol>
  <symbol id="f-news" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#4c8bf5"/><circle cx="8" cy="8" r="4.4" fill="none" stroke="#fff" stroke-width="1.3"/><circle cx="8" cy="8" r="1.7" fill="#fff"/></symbol>
  <symbol id="f-shop" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#f08c00"/><path d="M4.4 6h7.2l-.6 6H5z" fill="#fff"/><path d="M6.3 6V5a1.7 1.7 0 0 1 3.4 0v1" fill="none" stroke="#fff" stroke-width="1.1"/></symbol>
  <symbol id="f-ets" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#0a5a8a"/><text x="8" y="11" text-anchor="middle" font-family="Segoe UI,sans-serif" font-size="6.5" font-weight="700" fill="#fff">GRE</text></symbol>
  <symbol id="f-stateu" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#7a1f2b"/><text x="8" y="11.6" text-anchor="middle" font-family="Georgia,serif" font-size="9.5" font-weight="700" fill="#fff">S</text></symbol>
  <symbol id="f-studi" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#2f9e6e"/><path d="M5 10.4c.6.8 1.6 1.2 3 1.2 1.6 0 2.8-.7 2.8-1.9 0-2.6-5.4-1.4-5.4-3.9 0-1.1 1-1.9 2.6-1.9 1.2 0 2.1.4 2.6 1.1" fill="none" stroke="#fff" stroke-width="1.4" stroke-linecap="round"/></symbol>
  <symbol id="f-linear" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#5e6ad2"/><path d="M4 9.6 6.4 12M4 7l5 5M4.6 4.6l6.8 6.8M7 4l5 5M9.6 4 12 6.4" stroke="#fff" stroke-width="1" stroke-linecap="round"/></symbol>
  <symbol id="f-mdn" viewBox="0 0 16 16"><rect width="16" height="16" rx="3.6" fill="#15141a"/><path d="M4 11.6 6.6 4.4M7.2 11.6 9.8 4.4M10.6 4.4v7.2" stroke="#fff" stroke-width="1.3" stroke-linecap="round"/></symbol>
  <symbol id="f-spotify" viewBox="0 0 16 16"><circle cx="8" cy="8" r="8" fill="#1fb866"/><path d="M4.3 6.2c2.6-.8 5.2-.6 7.4.6M4.8 8.4c2.2-.6 4.4-.4 6.2.5M5.3 10.4c1.8-.4 3.4-.3 4.8.4" fill="none" stroke="#0b3d22" stroke-width="1.2" stroke-linecap="round"/></symbol>

    <!-- UI icons: 16px grid, 1.5px stroke. -->
  <symbol id="i-side" viewBox="0 0 16 16"><rect x="2" y="3" width="12" height="10" rx="2.2"/><path d="M6.2 3v10"/></symbol>
  <symbol id="i-back" viewBox="0 0 16 16"><path d="M9.8 3.5 5.3 8l4.5 4.5"/></symbol>
  <symbol id="i-fwd" viewBox="0 0 16 16"><path d="M6.2 3.5 10.7 8l-4.5 4.5"/></symbol>
  <symbol id="i-reload" viewBox="0 0 16 16"><path d="M12.6 8.4A4.7 4.7 0 1 1 11.2 4.6M12.4 2.6v2.6H9.8"/></symbol>
  <symbol id="i-plus" viewBox="0 0 16 16"><path d="M8 3.2v9.6M3.2 8h9.6"/></symbol>
  <symbol id="i-library" viewBox="0 0 16 16"><rect x="2.4" y="3" width="3" height="10" rx=".9"/><rect x="6.4" y="3" width="3" height="10" rx=".9"/><path d="m10.6 4.3 2.2-.6c.4-.1.8.1.9.5l2 7.3c.1.4-.1.8-.5.9l-2.2.6c-.4.1-.8-.1-.9-.5l-2-7.3c-.1-.4.1-.8.5-.9z" transform="translate(-1.4 .4)"/></symbol>
  <symbol id="i-search" viewBox="0 0 16 16"><circle cx="7.2" cy="7.2" r="4.3"/><path d="m10.4 10.4 3 3"/></symbol>
  <symbol id="i-lock" viewBox="0 0 16 16"><rect x="3.8" y="7" width="8.4" height="6.2" rx="1.6"/><path d="M5.7 7V5.5a2.3 2.3 0 0 1 4.6 0V7"/></symbol>
  <symbol id="i-sliders" viewBox="0 0 16 16"><path d="M2.8 5h5.6M11.6 5h1.6M2.8 11h1.6M7.6 11h5.6"/><circle cx="10" cy="5" r="1.6"/><circle cx="6" cy="11" r="1.6"/></symbol>
  <symbol id="i-link" viewBox="0 0 16 16"><path d="M7 9a2.5 2.5 0 0 0 3.5 0l2-2A2.5 2.5 0 0 0 9 3.5l-.6.6M9 7a2.5 2.5 0 0 0-3.5 0l-2 2A2.5 2.5 0 0 0 7 12.5l.6-.6"/></symbol>
  <symbol id="i-x" viewBox="0 0 16 16"><path d="m4.6 4.6 6.8 6.8M11.4 4.6l-6.8 6.8"/></symbol>
  <symbol id="i-chevr" viewBox="0 0 16 16"><path d="M6.4 4 10.4 8l-4 4"/></symbol>
  <symbol id="i-chevd" viewBox="0 0 16 16"><path d="M4 6.4 8 10.4l4-4"/></symbol>
  <symbol id="i-more" viewBox="0 0 16 16"><circle cx="3.8" cy="8" r=".6"/><circle cx="8" cy="8" r=".6"/><circle cx="12.2" cy="8" r=".6"/></symbol>
  <symbol id="i-archive" viewBox="0 0 16 16"><rect x="2.4" y="3" width="11.2" height="3.2" rx="1"/><path d="M3.4 6.2v5.9c0 .6.4 1 1 1h7.2c.6 0 1-.4 1-1V6.2M6.4 8.8h3.2"/></symbol>
  <symbol id="i-copy" viewBox="0 0 16 16"><rect x="5.4" y="5.4" width="7.6" height="7.6" rx="1.6"/><path d="M3 10.4V4.2C3 3.5 3.5 3 4.2 3h6.2"/></symbol>
  <symbol id="i-globe" viewBox="0 0 16 16"><circle cx="8" cy="8" r="5.6"/><path d="M2.4 8h11.2M8 2.4c1.5 1.6 2.3 3.6 2.3 5.6s-.8 4-2.3 5.6M8 2.4C6.5 4 5.7 6 5.7 8s.8 4 2.3 5.6"/></symbol>
  <symbol id="i-bell" viewBox="0 0 16 16"><path d="M4.2 11V7.4a3.8 3.8 0 0 1 7.6 0V11l1 1.2H3.2zM6.7 13.6a1.4 1.4 0 0 0 2.6 0"/></symbol>
  <symbol id="i-shield" viewBox="0 0 16 16"><path d="M8 2.5 3.6 4.2v3.5c0 2.9 1.8 4.8 4.4 5.8 2.6-1 4.4-2.9 4.4-5.8V4.2z"/></symbol>
  <symbol id="i-arrowr" viewBox="0 0 16 16"><path d="M3.4 8h9.2M9 4.4 12.6 8 9 11.6"/></symbol>
  <symbol id="i-clock" viewBox="0 0 16 16"><circle cx="8" cy="8" r="5.6"/><path d="M8 5v3.2l2 1.3"/></symbol>
  <symbol id="i-download" viewBox="0 0 16 16"><path d="M8 2.8v7.4M5 7.4 8 10.4l3-3M3.2 13h9.6"/></symbol>
  <symbol id="i-check" viewBox="0 0 16 16"><path d="m3.6 8.4 2.8 2.8 6-6.4"/></symbol>
  <symbol id="i-trash" viewBox="0 0 16 16"><path d="M3.2 4.6h9.6M6.4 4.6V3.4h3.2v1.2M4.6 4.6l.6 8.1c0 .5.4.9.9.9h3.8c.5 0 .9-.4.9-.9l.6-8.1"/></symbol>
  <symbol id="i-pause" viewBox="0 0 16 16"><path d="M5.6 3.8v8.4M10.4 3.8v8.4"/></symbol>
  <symbol id="i-play" viewBox="0 0 16 16"><path d="M5.2 3.6c0-.5.5-.8 1-.5l6.2 4.3c.4.3.4.9 0 1.2l-6.2 4.3c-.5.3-1 0-1-.5z"/></symbol>
  <symbol id="i-hand" viewBox="0 0 16 16"><path d="M5.4 8.4V4.2a1 1 0 0 1 2 0v3.4M7.4 7.2V3.4a1 1 0 0 1 2 0v3.8M9.4 7.4V4.4a1 1 0 0 1 2 0v4.8c0 2.6-1.6 4.4-4 4.4-1.6 0-2.6-.8-3.4-2L2.6 9c-.4-.6-.2-1.2.4-1.4.4-.2.9 0 1.2.4l1.2 1.4"/></symbol>
  <symbol id="i-stop" viewBox="0 0 16 16"><rect x="4" y="4" width="8" height="8" rx="1.6"/></symbol>
  <symbol id="i-eye" viewBox="0 0 16 16"><path d="M1.8 8S4 3.8 8 3.8 14.2 8 14.2 8 12 12.2 8 12.2 1.8 8 1.8 8z"/><circle cx="8" cy="8" r="2"/></symbol>
  <symbol id="i-eyeoff" viewBox="0 0 16 16"><path d="M6.4 4c.5-.1 1-.2 1.6-.2 4 0 6.2 4.2 6.2 4.2s-.6 1.2-1.8 2.4M9.6 11.9c-.5.2-1 .3-1.6.3C4 12.2 1.8 8 1.8 8s.8-1.5 2.4-2.8M2.6 2.6l10.8 10.8"/></symbol>
  <symbol id="i-file" viewBox="0 0 16 16"><path d="M4 2.6h5l3 3v7.6c0 .3-.3.6-.6.6H4.6c-.3 0-.6-.3-.6-.6z"/><path d="M9 2.6v3h3"/></symbol>
  <symbol id="i-face" viewBox="0 0 16 16"><path d="M2.6 5.4V4c0-.8.6-1.4 1.4-1.4h1.4M10.6 2.6H12c.8 0 1.4.6 1.4 1.4v1.4M13.4 10.6V12c0 .8-.6 1.4-1.4 1.4h-1.4M5.4 13.4H4c-.8 0-1.4-.6-1.4-1.4v-1.4M6 6.4v.8M10 6.4v.8M8 6.6v2.2h-.6M6.2 10.6c1 .8 2.6.8 3.6 0"/></symbol>
  <symbol id="i-plug" viewBox="0 0 16 16"><path d="M6 2.6v3M10 2.6v3M4.4 5.6h7.2v2.2a3.6 3.6 0 0 1-7.2 0zM8 11.4v2.2"/></symbol>
  <symbol id="i-gear" viewBox="0 0 16 16"><circle cx="8" cy="8" r="2"/><path d="M8 2.2v1.4M8 12.4v1.4M2.2 8h1.4M12.4 8h1.4M3.9 3.9l1 1M11.1 11.1l1 1M3.9 12.1l1-1M11.1 4.9l1-1"/></symbol>
  <symbol id="i-key" viewBox="0 0 16 16"><circle cx="5.6" cy="10.4" r="2.6"/><path d="m7.5 8.5 5-5M10.8 5.2l1.7 1.7"/></symbol>
  <symbol id="i-rewind" viewBox="0 0 16 16"><path d="M2.8 8a5.2 5.2 0 1 0 1.6-3.8M2.6 2.8v2.6h2.6M8 5.2V8l2 1.2"/></symbol>
  <symbol id="i-sort" viewBox="0 0 16 16"><path d="M2.8 4.2h6.4M2.8 8h4.4M2.8 11.8h2.6M11.4 3.6v8.8M9.4 10.4l2 2 2-2"/></symbol>
  <symbol id="i-thread" viewBox="0 0 16 16"><path d="M2.8 4.4c0-.9.7-1.6 1.6-1.6h7.2c.9 0 1.6.7 1.6 1.6v4.8c0 .9-.7 1.6-1.6 1.6H7.2L4.4 13v-2.2c-.9 0-1.6-.7-1.6-1.6z"/><path d="M5.6 5.6h4.8M5.6 8h3"/></symbol>
  <symbol id="i-bookmark" viewBox="0 0 16 16"><path d="M4.6 3.4c0-.5.4-.9.9-.9h5c.5 0 .9.4.9.9v9.8L8 10.9l-3.4 2.3z"/></symbol>
  <symbol id="i-cap" viewBox="0 0 16 16"><path d="M8 3.4 1.8 6.4 8 9.4l6.2-3zM4.4 7.7v3c1 .9 2.2 1.4 3.6 1.4s2.6-.5 3.6-1.4v-3M14.2 6.4v3.4"/></symbol>
  <symbol id="i-undo" viewBox="0 0 16 16"><path d="M5.4 3.6 2.6 6.4l2.8 2.8M2.8 6.4h6.4a3.8 3.8 0 0 1 0 7.6H7"/></symbol>
  <symbol id="i-pencil" viewBox="0 0 16 16"><path d="M10.4 3.2 12.8 5.6 6 12.4l-3 .6.6-3z"/></symbol>
  <symbol id="i-receipt" viewBox="0 0 16 16"><path d="M4 2.6h8v10.8l-1.4-1-1.3 1-1.3-1-1.3 1-1.3-1-1.4 1z"/><path d="M6 5.6h4M6 8h4"/></symbol>
  <symbol id="i-cpu" viewBox="0 0 16 16"><rect x="4" y="4" width="8" height="8" rx="1.6"/><path d="M6.4 2.4V4M9.6 2.4V4M6.4 12v1.6M9.6 12v1.6M2.4 6.4H4M2.4 9.6H4M12 6.4h1.6M12 9.6h1.6"/></symbol>
  <symbol id="i-cloud" viewBox="0 0 16 16"><path d="M4.4 12.4h7.4a2.6 2.6 0 0 0 .2-5.2 3.8 3.8 0 0 0-7.2-.8 3 3 0 0 0-.4 6z"/></symbol>
  <symbol id="i-folder" viewBox="0 0 16 16"><path d="M1.5 4c0-.9.7-1.5 1.5-1.5h3.1c.4 0 .8.2 1.1.5l.9 1h4.9c.8 0 1.5.7 1.5 1.5v6.6c0 .8-.7 1.5-1.5 1.5H3c-.8 0-1.5-.7-1.5-1.5z" fill="currentColor" stroke="none"/><path d="M1.5 6.4c0-.5.4-.9.9-.9h11.2c.5 0 .9.4.9.9v5.7c0 .8-.7 1.5-1.5 1.5H3c-.8 0-1.5-.7-1.5-1.5z" fill="#fff" fill-opacity=".26" stroke="none"/></symbol>
  <symbol id="i-folder-open" viewBox="0 0 16 16"><path d="M1.5 4c0-.9.7-1.5 1.5-1.5h3.1c.4 0 .8.2 1.1.5l.9 1h4.9c.8 0 1.5.7 1.5 1.5V7H1.5z" fill="currentColor" fill-opacity=".75" stroke="none"/><path d="M1.5 4v8.1c0 .8.7 1.5 1.5 1.5h9.8c.7 0 1.2-.4 1.4-1l1.4-4.3c.2-.6-.3-1.3-1-1.3H4.4c-.6 0-1.2.4-1.4 1L1.5 12" fill="currentColor" stroke="none"/><path d="M3 13.6h9.8c.7 0 1.2-.4 1.4-1l1.4-4.3c.2-.6-.3-1.3-1-1.3H4.4c-.6 0-1.2.4-1.4 1z" fill="#fff" fill-opacity=".26" stroke="none"/></symbol>
  <symbol id="i-spark" viewBox="0 0 16 16"><path d="M8 2.4c.4 2.8 1.6 4 4.4 4.4-2.8.4-4 1.6-4.4 4.4-.4-2.8-1.6-4-4.4-4.4 2.8-.4 4-1.6 4.4-4.4zM12.6 10.6c.2 1.1.6 1.6 1.6 1.8-1 .2-1.4.6-1.6 1.6-.2-1-.6-1.4-1.6-1.6 1-.2 1.4-.7 1.6-1.8z"/></symbol>
  <symbol id="i-cursor" viewBox="0 0 20 20"><path d="M3.5 2.5 16 9.2l-5.6 1.6-2.6 5.2z" stroke="#fff" stroke-width="1.4" stroke-linejoin="round"/></symbol>
</svg>`;

// Shared by rewind.html and live-view.html. The sprite comes from docs/design/proposals/2026-12-06-ai.html.
// Site icons are stand-in shapes, as in that proposal. The app shows each site's real icon.
const q = new URLSearchParams(location.search);
const THEME = q.get('theme') === 'dark' ? 'dark' : 'light';
const SHOT = q.has('shot');
const I = (n, cls = '') => '<svg class="ic ' + cls + '"><use href="#i-' + n + '"/></svg>';
const F = (n) => '<svg class="fv"><use href="#f-' + n + '"/></svg>';
const SPACES = [['School', 42], ['Dev', 250], ['Personal', 155], ['Work', 300]];

function topRow() {
  return '<div class="top"><button class="ib">' + I('side') + '</button><button class="ib">' + I('back') + '</button><button class="ib off">' + I('fwd') + '</button><button class="ib">' + I('reload') + '</button><span class="grow"></span>'
    + '<span class="wb"><svg viewBox="0 0 10 10"><path d="M1 5h8"/></svg></span><span class="wb"><svg viewBox="0 0 10 10"><rect x="1.5" y="1.5" width="7" height="7" rx="1"/></svg></span><span class="wb"><svg viewBox="0 0 10 10"><path d="m1.5 1.5 7 7M8.5 1.5l-7 7"/></svg></span></div>';
}
function footRow({ library = false, dot = '' } = {}) {
  return '<div class="foot"><button class="ib' + (library ? ' on' : '') + '">' + I('library') + '</button><span class="grow"></span><div class="spaces">'
    + SPACES.map(([n, h], i) => '<span class="sp' + (i === 0 ? ' on' : '') + '" style="--sh:' + h + '" title="' + n + '"><i></i>' + (dot === n ? '<u></u>' : '') + '</span>').join('')
    + '</div><span class="grow"></span><button class="ib">' + I('plus') + '</button></div>';
}
// The sidebar every screen shares: address, favorites, pinned folders, then Today.
function sidebar({ addr, today, library = false, dot = '' }) {
  const favs = ['gh', 'vercel', 'mail', 'canvas', 'cal', 'linear'].map((f) => '<span class="tile">' + F(f) + '</span>').join('');
  const folders = [['jaal', 6], ['Chitti', 4], ['Studi', 3]].map(([n, c]) => '<div class="row folder">' + I('folder') + '<span class="t">' + n + '</span><span class="n">' + c + '</span></div>').join('');
  return '<aside class="side">' + topRow() + '<div class="url"><span class="t">' + addr + '</span></div><div class="favs">' + favs + '</div>' + folders
    + '<div class="divider"><hr><span>Clean up</span><span>Clear</span></div>'
    + '<div class="row quiet">' + I('plus') + '<span class="t">New tab</span></div>' + today + '<span class="grow"></span>' + footRow({ library, dot }) + '</aside>';
}
const tab = (f, title, { on = false, tail = '', mark = '' } = {}) =>
  '<div class="row' + (on ? ' on' : '') + '"><span class="fvw">' + F(f) + mark + '</span><span class="t">' + title + '</span>' + (tail ? '<span class="tail">' + tail + '</span>' : '') + '</div>';

// Page setup: sprite, theme, the state switcher, and fit-to-width when browsing.
function mount({ title, states, state, note, render }) {
  document.body.dataset.theme = THEME;
  if (SHOT) document.body.classList.add('shot');
  const link = (s, t) => '?state=' + s + (t === 'dark' ? '&theme=dark' : '');
  document.body.innerHTML = SPRITE + '<div class="sheet"><div class="sheet-head"><h1>' + title + '</h1><span class="seg">'
    + states.map(([id, label]) => '<a href="' + link(id, THEME) + '" aria-current="' + (id === state) + '">' + label + '</a>').join('')
    + '</span><span class="seg"><a href="' + link(state, 'light') + '" aria-current="' + (THEME === 'light') + '">Light</a><a href="' + link(state, 'dark') + '" aria-current="' + (THEME === 'dark') + '">Dark</a></span></div>'
    + '<p class="sheet-note">' + note + '</p><div class="fit"><div class="win" data-theme="' + THEME + '">' + render() + '</div></div></div>';
  if (!SHOT) {
    const fit = () => {
      const win = document.querySelector('.win'), box = document.querySelector('.fit');
      const s = Math.min(1, box.clientWidth / 1440);
      win.style.transform = 'scale(' + s + ')';
      box.style.height = 900 * s + 'px';
    };
    fit(); addEventListener('resize', fit);
  }
}
