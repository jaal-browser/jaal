#ifndef JAAL_GLASS_ACCENT_WIN_H_
#define JAAL_GLASS_ACCENT_WIN_H_

#include "base/win/windows_types.h"

namespace jaal {

// Turns the blur of what is behind `hwnd` on or off, tinted light or dark.
// It uses the user32 accent policy, which keeps blurring while an owned window
// is inactive, and falls back to DWM's transient backdrop before Windows 10
// 1809 or without that export.
void ApplyGlass(HWND hwnd, bool glass, bool dark);

}  // namespace jaal

#endif  // JAAL_GLASS_ACCENT_WIN_H_
