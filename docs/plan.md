# Current plan

The alpha targets Windows and Apple Silicon. Chromium owns browser services and native windows. GPUI owns the sidebar, spaces, command bar and setup.

1. Verify the optimized Windows build with the browser suite and daily-use check. Package and test the installer and update path.
2. Port window hosting, input and startup to AppKit. Apply the build and browser acceptance criteria in the [Mac port plan](engine-mac.md).
3. Keep Chrome's navigation, session restore, downloads, passwords, permissions and Web Store extensions working. Check the native prompts and extension popups on each platform.
4. Keep the shared GPUI overlay optional while it goes through input, visual and performance checks. See the [Windows overlay design](engine.md#windows-overlays).

## Alpha decisions

- Onboarding uses option A, a small standalone window with one choice per screen and a thin progress line.
- The address bar uses option B, one ranked list with an inline top hit, full-width search suggestions and `>` for commands.
- Use Velopack for automatic updates from GitHub Releases. The [Windows update feed](depot.md#windows-update-feed) is in place.
- Use Chromium's component updater for Widevine on Windows. Add [VMP signing](depot.md#widevine-vmp-signing-on-windows) for services that require it. Keep WebView2 tabs for PlayReady-only content and WebKit tabs for FairPlay-only content as future fallbacks.
- Ship the alpha without production code signing. Apple Silicon tester bundles use ad-hoc signatures.
- Sync is outside alpha scope.
- jaal's distributed app is GPL-3.0. It carries Helium's patches and a built-in uBlock Origin, both GPL-3.0, as Ardia does. See the [Helium plan](engine-helium.md).
- Publish the alpha for Mac and Windows.
