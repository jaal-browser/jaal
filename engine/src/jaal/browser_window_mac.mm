#include "jaal/browser_window.h"

#include "ui/gfx/native_ui_types.h"

namespace jaal {

void* JaalBrowserWindow::GetNativeNSWindowHandle() const {
  return (__bridge void*)GetNativeWindow().GetNativeNSWindow();
}

}  // namespace jaal
