#include "jaal/sub_profile.h"

#include <memory>
#include <utility>

#include "base/functional/bind.h"
#include "base/functional/callback_helpers.h"
#include "base/memory/weak_ptr.h"
#include "base/supports_user_data.h"
#include "base/task/sequenced_task_runner.h"
#include "base/time/time.h"
#include "chrome/browser/lifetime/application_lifetime_desktop.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/profiles/profile_destroyer.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface_iterator.h"
#include "chrome/browser/ui/browser_window/public/create_browser_window.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/browser_thread.h"
#include "jaal/browser_window.h"
#include "jaal/engine.h"

namespace jaal {

namespace {

const char kSubProfileKey[] = "jaal sub-profile";
// A page still using the profile gets this long to go, as for DevTools'
// browser contexts.
constexpr base::TimeDelta kDestroyTimeout = base::Seconds(60);

bool HasWindow(Profile* profile) {
  bool found = false;
  ForEachCurrentBrowserWindowInterfaceOrderedByActivation(
      [&](BrowserWindowInterface* browser) {
        found = browser->GetProfile() == profile;
        return !found;
      });
  return found;
}

}  // namespace

bool IsSubProfile(content::BrowserContext* context) {
  return context->GetUserData(kSubProfileKey) != nullptr;
}

bool IsPrivateProfile(content::BrowserContext* context) {
  return context->IsOffTheRecord() && !IsSubProfile(context);
}

void ReleaseSubProfile(Profile* profile) {
  if (!IsSubProfile(profile) || HasWindow(profile)) {
    return;
  }
  // Chrome destroys only the main private profile with its last window.
  // Chrome posts the closed browser's deletion right after this call, so the
  // profile goes one task later than that.
  auto destroy = base::BindOnce(
      [](base::WeakPtr<Profile> profile) {
        if (profile && !HasWindow(profile.get())) {
          ProfileDestroyer::DestroyOTRProfileWhenAppropriateWithTimeout(
              profile.get(), kDestroyTimeout);
        }
      },
      profile->GetWeakPtr());
  const auto runner = base::SequencedTaskRunner::GetCurrentDefault();
  runner->PostTask(
      FROM_HERE,
      base::BindOnce(base::IgnoreResult(&base::SequencedTaskRunner::PostTask),
                     runner, FROM_HERE, std::move(destroy)));
}

jaal_status Engine::SubProfileOpen(jaal_handle handle, jaal_handle* out_window) {
  DCHECK_CURRENTLY_ON(content::BrowserThread::UI);
  if (!out_window) {
    return JAAL_ERR_INVALID;
  }
  if (quitting_) {
    return JAAL_ERR_CANCELLED;
  }
  JaalBrowserWindow* from = windows_.Get(handle);
  if (!from) {
    return JAAL_ERR_GONE;
  }
  Profile* parent = from->browser()->GetProfile()->GetOriginalProfile();
  if (IsPrivateProfile(from->browser()->GetProfile()) ||
      !parent->IsRegularProfile()) {
    return JAAL_ERR_DENIED;
  }
  // Chrome allows windows in an extra off-the-record profile only under its
  // DevTools ID prefix.
  Profile* profile = parent->GetOffTheRecordProfile(
      Profile::OTRProfileID::CreateUniqueForDevTools(),
      /*create_if_needed=*/true);
  profile->SetUserData(kSubProfileKey,
                       std::make_unique<base::SupportsUserData::Data>());
  if (GetBrowserWindowCreationStatusForProfile(*profile) !=
      BrowserWindowInterface::CreationStatus::kOk) {
    ReleaseSubProfile(profile);
    return JAAL_ERR_DENIED;
  }
  BrowserWindowInterface* browser = CreateBrowserWindow(
      BrowserWindowCreateParams(*profile, /*from_user_gesture=*/true));
  JaalBrowserWindow* window =
      browser ? JaalBrowserWindow::FromBrowser(browser) : nullptr;
  if (!window) {
    ReleaseSubProfile(profile);
    return JAAL_ERR_INTERNAL;
  }
  // The agent's window must not take the user's focus.
  window->ShowInactive();
  *out_window = windows_.Find(window).value();
  OnWindowStateChanged(window);
  return JAAL_OK;
}

jaal_status Engine::SubProfileClose(jaal_handle handle) {
  DCHECK_CURRENTLY_ON(content::BrowserThread::UI);
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  Profile* profile = window->browser()->GetProfile();
  if (!IsSubProfile(profile)) {
    return JAAL_ERR_DENIED;
  }
  // The last window's OnBrowserClosed destroys the profile.
  chrome::CloseAllBrowsersWithIncognitoProfile(profile,
                                               /*skip_beforeunload=*/true);
  return JAAL_OK;
}

jaal_status ApiSubProfileOpen(jaal_handle window, jaal_handle* out_window) {
  ScopedApiCall call;
  return Engine::Get().SubProfileOpen(window, out_window);
}

jaal_status ApiSubProfileClose(jaal_handle window) {
  ScopedApiCall call;
  return Engine::Get().SubProfileClose(window);
}

}  // namespace jaal
