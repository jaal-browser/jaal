#ifndef JAAL_EXTENSIONS_H_
#define JAAL_EXTENSIONS_H_

#include <map>
#include <memory>
#include <string>
#include <vector>

#include "base/functional/callback.h"
#include "base/memory/raw_ptr.h"
#include "base/scoped_observation.h"
#include "chrome/browser/extensions/extension_action_dispatcher.h"
#include "chrome/browser/ui/toolbar/toolbar_actions_model.h"
#include "extensions/browser/extension_action_icon_factory.h"
#include "ui/gfx/image/image.h"

class Profile;

namespace content {
class WebContents;
}

namespace jaal {

// One extension as the app's site controls show it, for one tab.
struct ExtensionEntry {
  std::string id;
  std::string name;
  // The action's title on this tab: what Chrome shows as the button's
  // tooltip, such as "uBlock Origin (12 blocked)".
  std::string title;
  std::string badge;
  // 0xAARRGGBB.
  uint32_t badge_color = 0;
  bool pinned = false;
  // Whether the action is on for this tab. A page action, or an action the
  // extension turned off here, still lists, greyed.
  bool enabled = false;
  gfx::Image icon;
};

// The extensions of one profile with a toolbar action, the way Chrome's
// toolbar sees them: ToolbarActionsModel for the list and the pins, which
// Chrome saves in the profile's prefs, and each action's per-tab state.
// Calls `changed` (never synchronously) whenever any of it may have changed.
class ProfileExtensions
    : public ToolbarActionsModel::Observer,
      public extensions::ExtensionActionDispatcher::Observer,
      public extensions::ExtensionActionIconFactory::Observer {
 public:
  ProfileExtensions(Profile* profile, base::RepeatingClosure changed);
  ProfileExtensions(const ProfileExtensions&) = delete;
  ProfileExtensions& operator=(const ProfileExtensions&) = delete;
  ~ProfileExtensions() override;

  // Every extension with an action, sorted by name, with its state on the
  // page `contents` shows.
  std::vector<ExtensionEntry> List(content::WebContents* contents);

  // False when the profile has no such extension.
  bool SetPinned(const std::string& id, bool pinned);

 private:
  // ToolbarActionsModel::Observer:
  void OnToolbarActionAdded(const ToolbarActionsModel::ActionId& id) override;
  void OnToolbarActionRemoved(const ToolbarActionsModel::ActionId& id) override;
  void OnToolbarActionUpdated(const ToolbarActionsModel::ActionId& id) override;
  void OnToolbarModelInitialized() override;
  void OnToolbarPinnedActionsChanged() override;
  void OnToolbarActionsModelShutdown() override;

  // ExtensionActionDispatcher::Observer:
  void OnExtensionActionUpdated(
      extensions::ExtensionAction* extension_action,
      content::WebContents* web_contents,
      content::BrowserContext* browser_context) override;
  void OnShuttingDown() override;

  // ExtensionActionIconFactory::Observer: an icon finished loading.
  void OnIconUpdated() override;

  const raw_ptr<Profile> profile_;
  base::RepeatingClosure changed_;
  // One per extension, made the first time it lists: it loads the action's
  // icon files and calls OnIconUpdated when they arrive.
  std::map<std::string, std::unique_ptr<extensions::ExtensionActionIconFactory>>
      icon_factories_;

  base::ScopedObservation<ToolbarActionsModel, ToolbarActionsModel::Observer>
      toolbar_observation_{this};
  base::ScopedObservation<extensions::ExtensionActionDispatcher,
                          extensions::ExtensionActionDispatcher::Observer>
      action_observation_{this};
};

}  // namespace jaal

#endif  // JAAL_EXTENSIONS_H_
