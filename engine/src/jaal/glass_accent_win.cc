#include "jaal/glass_accent_win.h"

#include <windows.h>

#include <dwmapi.h>

#include "base/logging.h"
#include "base/memory/raw_ptr_exclusion.h"
#include "base/win/windows_version.h"

namespace jaal {

namespace {

bool SetGlassAccent(HWND hwnd, bool glass, bool dark) {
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
  constexpr int kBlurBehind = 3;
  constexpr int kAcrylicBlurBehind = 4;
  const int blur_state = build >= 22000 ? kAcrylicBlurBehind : kBlurBehind;
  AccentPolicy policy{glass ? blur_state : kDisabled, 0,
                      glass ? (dark ? 0x6B000000u : 0x73FFFFFFu) : 0u, 0};
  CompositionData data{kAccentPolicy, &policy, sizeof(policy)};
  return set_attribute(hwnd, &data) != FALSE;
}

}  // namespace

void ApplyGlass(HWND hwnd, bool glass, bool dark) {
  // The system backdrop is drawn in the window's frame. Spread over the
  // whole client area, it shows wherever the paint lets it: Chrome draws
  // this window's contents with alpha (the native frame needs it).
  // Spread up from the bottom edge, not as a "sheet of glass" (-1): a
  // frame spread from the top brings Windows' own caption buttons with
  // it, and they showed through the clear sidebar at the top right.
  if (!glass) {
    SetGlassAccent(hwnd, false, dark);
  }
  MARGINS margins = glass ? MARGINS{0, 0, 0, 32767} : MARGINS{0, 0, 0, 0};
  ::DwmExtendFrameIntoClientArea(hwnd, &margins);
  DWM_SYSTEMBACKDROP_TYPE backdrop =
      glass ? DWMSBT_NONE : DWMSBT_MAINWINDOW;
  ::DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop,
                          sizeof(backdrop));
  if (glass && !SetGlassAccent(hwnd, true, dark)) {
    LOG(WARNING) << "jaal: accent policy unavailable";
    backdrop = DWMSBT_TRANSIENTWINDOW;
    ::DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop,
                            sizeof(backdrop));
  }
}

}  // namespace jaal
