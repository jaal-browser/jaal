#ifndef JAAL_TOOLBAR_BUTTON_PROVIDER_H_
#define JAAL_TOOLBAR_BUTTON_PROVIDER_H_

#include "base/memory/raw_ptr.h"
#include "chrome/browser/ui/views/frame/toolbar_button_provider.h"
#include "ui/base/unowned_user_data/scoped_unowned_user_data.h"

class BrowserWindowInterface;

namespace views {
class View;
}

namespace jaal {

// Chrome's prompts ask the window's ToolbarButtonProvider where to hang
// from: "Save password?" from the key in the address, "Save address?" from
// its icon there. Chrome's toolbar answers. jaal has no toolbar, so every
// answer is one empty view the app places at its own address field. Without
// a provider those prompts are dropped, or read a missing BrowserView.
//
// Everything else a toolbar offers (its buttons, the extensions container,
// focus traversal) jaal doesn't have, and the answer is null or empty.
// Chrome's callers check for that wherever a toolbar can be missing, as in
// a web app window.
class JaalToolbarButtonProvider : public ToolbarButtonProvider {
 public:
  JaalToolbarButtonProvider(BrowserWindowInterface* browser,
                            views::View* anchor);
  JaalToolbarButtonProvider(const JaalToolbarButtonProvider&) = delete;
  JaalToolbarButtonProvider& operator=(const JaalToolbarButtonProvider&) =
      delete;
  ~JaalToolbarButtonProvider() override;

  // ToolbarButtonProvider:
  ExtensionsContainerViews* GetExtensionsContainerViews() override;
  PinnedToolbarActions* GetPinnedToolbarActions() override;
  gfx::Size GetToolbarButtonSize() const override;
  views::BubbleAnchor GetDefaultExtensionDialogAnchor() override;
  page_actions::PageActionViewInterface* GetPageActionViewInterface(
      actions::ActionId action_id) override;
  AppMenuControl* GetAppMenuControl() override;
  gfx::Rect GetFindBarBoundingBox(int contents_bottom) override;
  void FocusToolbar() override;
  views::AccessiblePaneView* GetAsAccessiblePaneView() override;
  views::BubbleAnchor GetBubbleAnchor(
      std::optional<actions::ActionId> action_id) override;
  views::BubbleAnchor GetPageActionBubbleAnchor(
      actions::ActionId action_id) override;
  void ZoomChangedForActiveTab(bool can_show_bubble) override;
  AvatarToolbarButtonInterface* GetAvatarToolbarButtonInterface() override;
  ToolbarButton* GetBackButton() override;
  ReloadControl* GetReloadButton() override;
  ToolbarButton* GetDownloadButton() override;
  WebUIToolbarWebView* GetWebUIToolbarViewForTesting() override;

 private:
  const raw_ptr<views::View> anchor_;
  ui::ScopedUnownedUserData<ToolbarButtonProvider> scoped_user_data_;
};

}  // namespace jaal

#endif  // JAAL_TOOLBAR_BUTTON_PROVIDER_H_
