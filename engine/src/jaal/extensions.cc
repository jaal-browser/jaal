#include "jaal/extensions.h"

#include <algorithm>
#include <utility>

#include "base/functional/bind.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/single_thread_task_runner.h"
#include "chrome/browser/extensions/extension_action_dispatcher.h"
#include "chrome/browser/profiles/profile.h"
#include "components/sessions/content/session_tab_helper.h"
#include "content/public/browser/web_contents.h"
#include "extensions/browser/extension_action.h"
#include "extensions/browser/extension_action_icon_factory.h"
#include "extensions/browser/extension_action_manager.h"
#include "extensions/browser/extension_registry.h"
#include "extensions/common/extension.h"
#include "third_party/skia/include/core/SkColor.h"

namespace jaal {

ProfileExtensions::ProfileExtensions(Profile* profile,
                                     base::RepeatingClosure changed)
    : profile_(profile), changed_(std::move(changed)) {
  if (ToolbarActionsModel* model = ToolbarActionsModel::Get(profile)) {
    toolbar_observation_.Observe(model);
  }
  if (auto* dispatcher = extensions::ExtensionActionDispatcher::Get(profile)) {
    action_observation_.Observe(dispatcher);
  }
}

ProfileExtensions::~ProfileExtensions() = default;

std::vector<ExtensionEntry> ProfileExtensions::List(
    content::WebContents* contents) {
  std::vector<ExtensionEntry> entries;
  ToolbarActionsModel* model = ToolbarActionsModel::Get(profile_);
  if (!model || !model->actions_initialized()) {
    // The model loads with the profile; OnToolbarModelInitialized tells the
    // app to ask again.
    return entries;
  }
  auto* registry = extensions::ExtensionRegistry::Get(profile_);
  auto* actions = extensions::ExtensionActionManager::Get(profile_);
  const int tab_id =
      contents ? sessions::SessionTabHelper::IdForTab(contents).id()
               : extensions::ExtensionAction::kDefaultTabId;
  for (const ToolbarActionsModel::ActionId& id : model->action_ids()) {
    const extensions::Extension* extension =
        registry->enabled_extensions().GetByID(id);
    if (!extension) {
      continue;
    }
    extensions::ExtensionAction* action =
        actions->GetExtensionAction(*extension);
    if (!action) {
      continue;
    }
    ExtensionEntry entry;
    entry.id = id;
    entry.name = extension->name();
    entry.title = action->GetTitle(tab_id);
    entry.badge = action->GetDisplayBadgeText(tab_id);
    entry.badge_color = action->GetBadgeBackgroundColor(tab_id);
    entry.pinned = model->IsActionPinned(id);
    entry.enabled = action->GetIsVisible(tab_id);
    std::unique_ptr<extensions::ExtensionActionIconFactory>& factory =
        icon_factories_[id];
    if (!factory) {
      factory = std::make_unique<extensions::ExtensionActionIconFactory>(
          extension, action, this);
    }
    entry.icon = factory->GetIcon(tab_id);
    entries.push_back(std::move(entry));
  }
  std::sort(entries.begin(), entries.end(),
            [](const ExtensionEntry& a, const ExtensionEntry& b) {
              return a.name < b.name;
            });
  return entries;
}

bool ProfileExtensions::SetPinned(const std::string& id, bool pinned) {
  ToolbarActionsModel* model = ToolbarActionsModel::Get(profile_);
  if (!model || !model->HasAction(id)) {
    return false;
  }
  // Chrome saves the pin in the profile's prefs and tells observers, which
  // reaches OnToolbarPinnedActionsChanged.
  model->SetActionVisibility(id, pinned);
  return true;
}

void ProfileExtensions::OnToolbarActionAdded(
    const ToolbarActionsModel::ActionId& id) {
  changed_.Run();
}

void ProfileExtensions::OnToolbarActionRemoved(
    const ToolbarActionsModel::ActionId& id) {
  // The factory holds the extension's action, which goes with it.
  icon_factories_.erase(id);
  changed_.Run();
}

void ProfileExtensions::OnToolbarActionUpdated(
    const ToolbarActionsModel::ActionId& id) {
  changed_.Run();
}

void ProfileExtensions::OnToolbarModelInitialized() {
  changed_.Run();
}

void ProfileExtensions::OnToolbarPinnedActionsChanged() {
  changed_.Run();
}

void ProfileExtensions::OnToolbarActionsModelShutdown() {
  icon_factories_.clear();
  toolbar_observation_.Reset();
}

void ProfileExtensions::OnExtensionActionUpdated(
    extensions::ExtensionAction* extension_action,
    content::WebContents* web_contents,
    content::BrowserContext* browser_context) {
  // A badge, title or icon changed, such as an ad blocker's count.
  changed_.Run();
}

void ProfileExtensions::OnShuttingDown() {
  action_observation_.Reset();
}

void ProfileExtensions::OnIconUpdated() {
  changed_.Run();
}

}  // namespace jaal
