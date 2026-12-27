#include "jaal/adblock.h"

#include <optional>
#include <string>
#include <utility>

#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/logging.h"
#include "base/path_service.h"
#include "base/task/sequenced_task_runner.h"
#include "base/values.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/extensions/component_loader.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "components/prefs/pref_service.h"
#include "content/public/browser/browser_thread.h"
#include "extensions/browser/extension_file_task_runner.h"
#include "extensions/common/extension_l10n_util.h"
#include "extensions/common/file_util.h"
#include "jaal/browser_window.h"
#include "jaal/bundled_extension.h"
#include "jaal/engine.h"

namespace jaal {

namespace {

base::FilePath BundledExtensionDir() {
  base::FilePath exe_dir;
  base::PathService::Get(base::DIR_EXE, &exe_dir);
  return exe_dir.AppendASCII("extensions").AppendASCII("ublock");
}

// Runs on the extension file task runner: the manifest names its strings
// with __MSG_ keys, which Chrome resolves only for extensions it unpacks.
std::optional<base::DictValue> ReadManifest(const base::FilePath& dir) {
  std::string error;
  auto manifest = extensions::file_util::LoadManifest(dir, &error);
  if (manifest &&
      !extension_l10n_util::LocalizeExtension(
          dir, &*manifest,
          extension_l10n_util::GzippedMessagesPermission::kDisallow, &error)) {
    manifest.reset();
  }
  if (!manifest) {
    LOG(ERROR) << "jaal: no built-in uBlock Origin at " << dir << ": "
               << error;
  }
  return manifest;
}

void FinishAdd(Profile* profile,
               const base::FilePath& dir,
               std::optional<base::DictValue> manifest) {
  if (!manifest || !g_browser_process->profile_manager() ||
      !g_browser_process->profile_manager()->IsValidProfile(profile) ||
      !profile->GetPrefs()->GetBoolean(kAdblockEnabledPref)) {
    return;
  }
  auto* loader = extensions::ComponentLoader::Get(profile);
  const std::string id(kBundledExtensionId);
  loader->Remove(id);
  // The allowlist takes only jaal's id, so a manifest without jaal's key
  // never loads with a component's place in the profile.
  if (loader->Add(std::move(*manifest), dir) != id) {
    LOG(ERROR) << "jaal: the built-in uBlock Origin has the wrong key";
  }
}

}  // namespace

void AddBundledExtension(Profile* profile) {
  DCHECK_CURRENTLY_ON(content::BrowserThread::UI);
  if (!profile->GetPrefs()->GetBoolean(kAdblockEnabledPref)) {
    return;
  }
  const base::FilePath dir = BundledExtensionDir();
  extensions::GetExtensionFileTaskRunner()->PostTaskAndReplyWithResult(
      FROM_HERE, base::BindOnce(&ReadManifest, dir),
      base::BindOnce(&FinishAdd, profile, dir));
}

jaal_status Engine::AdblockGet(jaal_handle handle, uint8_t* out_enabled) {
  DCHECK_CURRENTLY_ON(content::BrowserThread::UI);
  if (!out_enabled) {
    return JAAL_ERR_INVALID;
  }
  auto* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  Profile* profile = window->browser()->GetProfile()->GetOriginalProfile();
  *out_enabled = profile->GetPrefs()->GetBoolean(kAdblockEnabledPref);
  return JAAL_OK;
}

jaal_status Engine::AdblockSet(jaal_handle handle, uint8_t enabled) {
  DCHECK_CURRENTLY_ON(content::BrowserThread::UI);
  auto* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  Profile* profile = window->browser()->GetProfile()->GetOriginalProfile();
  profile->GetPrefs()->SetBoolean(kAdblockEnabledPref, enabled != 0);
  if (enabled) {
    AddBundledExtension(profile);
  } else {
    extensions::ComponentLoader::Get(profile)->Remove(
        std::string(kBundledExtensionId));
  }
  return JAAL_OK;
}

jaal_status ApiAdblockGet(jaal_handle window, uint8_t* out_enabled) {
  ScopedApiCall call;
  return Engine::Get().AdblockGet(window, out_enabled);
}

jaal_status ApiAdblockSet(jaal_handle window, uint8_t enabled) {
  ScopedApiCall call;
  return Engine::Get().AdblockSet(window, enabled);
}

}  // namespace jaal
