#include "jaal/toolbar_button_provider.h"

#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/size.h"
#include "ui/views/accessible_pane_view.h"
#include "ui/views/view.h"

namespace jaal {

JaalToolbarButtonProvider::JaalToolbarButtonProvider(
    BrowserWindowInterface* browser,
    views::View* anchor)
    : anchor_(anchor),
      scoped_user_data_(browser->GetUnownedUserDataHost(), *this) {}

JaalToolbarButtonProvider::~JaalToolbarButtonProvider() = default;

ExtensionsContainerViews*
JaalToolbarButtonProvider::GetExtensionsContainerViews() {
  return nullptr;
}

PinnedToolbarActions* JaalToolbarButtonProvider::GetPinnedToolbarActions() {
  // SidePanelToolbarPinningController CHECKs this when it is not null.
  return nullptr;
}

gfx::Size JaalToolbarButtonProvider::GetToolbarButtonSize() const {
  return gfx::Size();
}

views::BubbleAnchor
JaalToolbarButtonProvider::GetDefaultExtensionDialogAnchor() {
  return views::BubbleAnchor(anchor_.get());
}

page_actions::PageActionViewInterface*
JaalToolbarButtonProvider::GetPageActionViewInterface(
    actions::ActionId action_id) {
  return nullptr;
}

AppMenuControl* JaalToolbarButtonProvider::GetAppMenuControl() {
  return nullptr;
}

gfx::Rect JaalToolbarButtonProvider::GetFindBarBoundingBox(
    int contents_bottom) {
  // jaal's find bar is the app's own.
  return gfx::Rect();
}

void JaalToolbarButtonProvider::FocusToolbar() {}

views::AccessiblePaneView*
JaalToolbarButtonProvider::GetAsAccessiblePaneView() {
  return nullptr;
}

views::BubbleAnchor JaalToolbarButtonProvider::GetBubbleAnchor(
    std::optional<actions::ActionId> action_id) {
  return views::BubbleAnchor(anchor_.get());
}

views::BubbleAnchor JaalToolbarButtonProvider::GetPageActionBubbleAnchor(
    actions::ActionId action_id) {
  return views::BubbleAnchor(anchor_.get());
}

void JaalToolbarButtonProvider::ZoomChangedForActiveTab(bool can_show_bubble) {
}

AvatarToolbarButtonInterface*
JaalToolbarButtonProvider::GetAvatarToolbarButtonInterface() {
  return nullptr;
}

ToolbarButton* JaalToolbarButtonProvider::GetBackButton() {
  return nullptr;
}

ReloadControl* JaalToolbarButtonProvider::GetReloadButton() {
  return nullptr;
}

ToolbarButton* JaalToolbarButtonProvider::GetDownloadButton() {
  return nullptr;
}

WebUIToolbarWebView*
JaalToolbarButtonProvider::GetWebUIToolbarViewForTesting() {
  return nullptr;
}

}  // namespace jaal
