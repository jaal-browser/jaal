#ifndef JAAL_GLASS_ACCENT_WIN_H_
#define JAAL_GLASS_ACCENT_WIN_H_

#include "base/win/windows_types.h"

namespace jaal {

enum class WindowGlass { kSolid, kClear, kLightBlur, kDarkBlur };

WindowGlass GlassForPaint(bool blur, float opacity, bool dark);
void ApplyGlass(HWND hwnd, WindowGlass glass);

}  // namespace jaal

#endif  // JAAL_GLASS_ACCENT_WIN_H_
