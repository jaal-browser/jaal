#include "jaal/engine.h"

#include <utility>

#include "base/files/file_path.h"
#include "base/functional/bind.h"
#include "base/strings/stringprintf.h"
#include "chrome/browser/browser_process.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_manager.h"
#include "chrome/browser/ui/browser_window/public/create_browser_window.h"
#include "content/public/browser/browser_thread.h"
#include "jaal/browser_window.h"

namespace jaal {

jaal_status ApiOpenAgentWindow(jaal_browser_reply reply, void* user_data) {
  DCHECK_CURRENTLY_ON(content::BrowserThread::UI);
  if (!reply)
    return JAAL_ERR_INVALID;
  Engine::Get().OpenAgentWindow(base::BindOnce(
      [](jaal_browser_reply callback, uintptr_t context, jaal_status status,
         jaal_handle window) {
        if (status != JAAL_OK) {
          callback(reinterpret_cast<void*>(context), status, nullptr);
          return;
        }
        const auto json = base::StringPrintf(
            R"({"window":{"slot":%u,"generation":%u}})", window.slot,
            window.generation);
        callback(reinterpret_cast<void*>(context), status, json.c_str());
      },
      reply, reinterpret_cast<uintptr_t>(user_data)));
  return JAAL_OK;
}

void Engine::OpenAgentWindow(
    base::OnceCallback<void(jaal_status, jaal_handle)> reply) {
  DCHECK_CURRENTLY_ON(content::BrowserThread::UI);
  if (quitting_) {
    std::move(reply).Run(JAAL_ERR_CANCELLED, {});
    return;
  }
  auto* manager = g_browser_process->profile_manager();
  if (!manager) {
    std::move(reply).Run(JAAL_ERR_INTERNAL, {});
    return;
  }
  // The pipe client cannot choose a Chromium profile or a filesystem path.
  const base::FilePath path =
      manager->user_data_dir().AppendASCII("Jaal Agent");
  manager->CreateProfileAsync(
      path, base::BindOnce(&Engine::OnAgentProfileLoaded,
                           weak_factory_.GetWeakPtr(), path, std::move(reply)));
}

void Engine::OnAgentProfileLoaded(
    const base::FilePath& path,
    base::OnceCallback<void(jaal_status, jaal_handle)> reply,
    Profile* profile) {
  if (quitting_) {
    std::move(reply).Run(JAAL_ERR_CANCELLED, {});
    return;
  }
  if (!profile || !profile->IsRegularProfile() || profile->GetPath() != path ||
      GetBrowserWindowCreationStatusForProfile(*profile) !=
          BrowserWindowInterface::CreationStatus::kOk) {
    std::move(reply).Run(JAAL_ERR_DENIED, {});
    return;
  }
  BrowserWindowInterface* browser = CreateBrowserWindow(
      BrowserWindowCreateParams(*profile, /*from_user_gesture=*/true));
  JaalBrowserWindow* window =
      browser ? JaalBrowserWindow::FromBrowser(browser) : nullptr;
  auto handle = window ? windows_.Find(window) : std::nullopt;
  if (!handle) {
    std::move(reply).Run(JAAL_ERR_INTERNAL, {});
    return;
  }
  // A paired client's initial window must not steal focus or consume personal
  // URLs queued by the system shell. A4 opens the first page under its lease.
  window->ShowInactive();
  OnWindowStateChanged(window);
  std::move(reply).Run(JAAL_OK, *handle);
}

}  // namespace jaal
