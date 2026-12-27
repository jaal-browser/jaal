#include "jaal/glass_accent_win.h"

#include <windows.h>

#include <dwmapi.h>

#include "base/logging.h"
#include "base/memory/raw_ptr_exclusion.h"
#include "base/win/windows_version.h"

namespace jaal {

namespace {

bool SetGlassAccent(HWND hwnd, WindowGlass glass) {
  // The accent policy keeps the desktop blur when an owned window is inactive.
  // Windows does not expose this attribute in the SDK.
  struct AccentPolicy {
    int state;
    DWORD flags;
    DWORD gradient_color;
    DWORD animation;
  };
  struct CompositionData {
    int attribute;
    // This layout is passed across the user32 ABI and borrows a local policy.
    RAW_PTR_EXCLUSION void* data;
    SIZE_T size;
  };
  using SetCompositionAttribute = BOOL(WINAPI*)(HWND, CompositionData*);
  static const auto set_attribute = reinterpret_cast<SetCompositionAttribute>(
      ::GetProcAddress(::GetModuleHandleW(L"user32.dll"),
                       "SetWindowCompositionAttribute"));
  const int build = base::win::OSInfo::GetInstance()->version_number().build;
  if (build < 17763 || !set_attribute) {
    return false;
  }
  constexpr int kAccentPolicy = 19;
  constexpr int kDisabled = 0;
  constexpr int kTransparentGradient = 2;
  constexpr DWORD kUseGradientColor = 2;
  constexpr int kBlurBehind = 3;
  constexpr int kAcrylicBlurBehind = 4;
  const int blur_state = build >= 22000 ? kAcrylicBlurBehind : kBlurBehind;
  AccentPolicy policy{kDisabled, 0, 0, 0};
  if (glass == WindowGlass::kClear) {
    // Acrylic can turn into a solid system color even with no paint on
    // top. At zero opacity let the desktop through without that material.
    policy = {kTransparentGradient, kUseGradientColor, 0, 0};
  } else if (glass != WindowGlass::kSolid) {
    policy = {blur_state, 0,
              glass == WindowGlass::kDarkBlur ? 0x6B000000u : 0x73FFFFFFu, 0};
  }
  CompositionData data{kAccentPolicy, &policy, sizeof(policy)};
  return set_attribute(hwnd, &data) != FALSE;
}

}  // namespace

WindowGlass GlassForPaint(bool blur, float opacity, bool dark) {
  if (!blur || opacity >= 1.f) {
    return WindowGlass::kSolid;
  }
  // Match the dial, which rounds to the nearest percent.
  if (opacity < 0.005f) {
    return WindowGlass::kClear;
  }
  return dark ? WindowGlass::kDarkBlur : WindowGlass::kLightBlur;
}

void ApplyGlass(HWND hwnd, WindowGlass glass) {
  // The system backdrop is drawn in the window's frame. Spread over the
  // whole client area, it shows wherever the paint lets it: Chrome draws
  // this window's contents with alpha (the native frame needs it).
  // Spread up from the bottom edge, not as a "sheet of glass" (-1): a
  // frame spread from the top brings Windows' own caption buttons with
  // it, and they showed through the clear sidebar at the top right.
  const bool solid = glass == WindowGlass::kSolid;
  if (solid) {
    SetGlassAccent(hwnd, glass);
  }
  MARGINS margins = solid ? MARGINS{0, 0, 0, 0} : MARGINS{0, 0, 0, 32767};
  ::DwmExtendFrameIntoClientArea(hwnd, &margins);
  DWM_SYSTEMBACKDROP_TYPE backdrop =
      solid ? DWMSBT_MAINWINDOW : DWMSBT_NONE;
  ::DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop,
                          sizeof(backdrop));
  if (!solid && !SetGlassAccent(hwnd, glass)) {
    LOG(WARNING) << "jaal: accent policy unavailable";
    backdrop = DWMSBT_TRANSIENTWINDOW;
    ::DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop,
                            sizeof(backdrop));
  }
}

}  // namespace jaal
