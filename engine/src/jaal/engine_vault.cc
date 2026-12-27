// The vault's C API entries (docs/engine.md "The vault"). The filler itself
// is in vault.cc; this file checks leases, profiles and the lock.

#include <algorithm>
#include <set>
#include <string>
#include <utility>

#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/sequenced_task_runner.h"
#include "base/values.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface_iterator.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/browser_thread.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "jaal/browser_service.h"
#include "jaal/browser_window.h"
#include "jaal/engine.h"
#include "jaal/sub_profile.h"
#include "jaal/vault.h"
#include "services/network/public/cpp/is_potentially_trustworthy.h"
#include "ui/base/idle/idle.h"

namespace jaal {

namespace {

#define JAAL_CHECK_UI_THREAD()   DCHECK_CURRENTLY_ON(content::BrowserThread::UI)

// The size always, the bytes when the buffer is there and big enough, as
// extensions_list describes.
jaal_status CopyJson(const std::string& text,
                     char* json,
                     uint32_t json_size,
                     uint32_t* out_size) {
  if (!out_size) {
    return JAAL_ERR_INVALID;
  }
  *out_size = static_cast<uint32_t>(text.size());
  if (!json) {
    return JAAL_OK;
  }
  if (json_size < text.size()) {
    return JAAL_ERR_INVALID;
  }
  std::copy(text.begin(), text.end(), json);
  return JAAL_OK;
}


// Replies {"status": "..."} on a later task: the app must not see a callback
// while it is inside a call, and a refused fill answers at once.
VaultTab::Reply VaultReply(jaal_browser_reply reply, void* user_data) {
  return base::BindOnce(
      [](jaal_browser_reply reply, uintptr_t user_data,
         std::string_view status) {
        base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
            FROM_HERE,
            base::BindOnce(
                [](jaal_browser_reply reply, uintptr_t user_data,
                   std::string json) {
                  reply(reinterpret_cast<void*>(user_data), JAAL_OK,
                        json.c_str());
                },
                reply, user_data,
                base::WriteJson(base::DictValue().Set("status", status))
                    .value_or("{}")));
      },
      reply, reinterpret_cast<uintptr_t>(user_data));
}

// A sub-profile uses its regular profile's passwords and vault lock.
Profile* VaultOwner(Profile* profile) {
  return IsSubProfile(profile) ? profile->GetOriginalProfile() : profile;
}

Profile* ProfileOf(content::WebContents* contents) {
  return VaultOwner(Profile::FromBrowserContext(contents->GetBrowserContext()));
}

}  // namespace

VaultTab* Engine::VaultForLease(jaal_handle handle, uint64_t epoch,
                                jaal_status& status) {
  auto* tab = tabs_.Get(handle);
  if (!tab) {
    status = JAAL_ERR_GONE;
    return nullptr;
  }
  auto* contents = tab->GetContents();
  auto* service = BrowserService::FromWebContents(contents);
  if (ProfileOf(contents)->IsOffTheRecord() || !service) {
    status = JAAL_ERR_DENIED;
    return nullptr;
  }
  status = service->CheckLease(epoch);
  if (status != JAAL_OK) {
    return nullptr;
  }
  VaultTab::CreateForWebContents(contents);
  auto* vault = VaultTab::FromWebContents(contents);
  vault->SetSealEvent(base::BindRepeating(
      [](base::WeakPtr<Engine> engine, jaal_handle tab, bool sealed) {
        if (engine) {
          engine->PostEvent(
              {.kind = JAAL_EVENT_VAULT_SEAL, .tab = tab, .active = sealed});
        }
      },
      weak_factory_.GetWeakPtr(), handle));
  WatchScreenLock();
  return vault;
}

jaal_status Engine::VaultListAccounts(jaal_handle tab, uint64_t epoch,
                                      char* json, uint32_t json_size,
                                      uint32_t* out_size) {
  JAAL_CHECK_UI_THREAD();
  jaal_status status = JAAL_OK;
  auto* vault = VaultForLease(tab, epoch, status);
  if (!vault) {
    return status;
  }
  std::string text;
  status = vault->ListAccounts(text);
  return status == JAAL_OK ? CopyJson(text, json, json_size, out_size) : status;
}

jaal_status Engine::VaultListLogins(jaal_handle handle, char* json,
                                    uint32_t json_size, uint32_t* out_size) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  auto* profile = VaultOwner(window->browser()->GetProfile());
  if (profile->IsOffTheRecord()) {
    return JAAL_ERR_DENIED;
  }
  std::string text;
  const auto status = jaal::VaultListLogins(profile, text);
  return status == JAAL_OK ? CopyJson(text, json, json_size, out_size) : status;
}

jaal_status Engine::VaultFill(jaal_handle tab, uint64_t epoch,
                              const char* account_id, bool submit,
                              jaal_browser_reply reply, void* user_data) {
  JAAL_CHECK_UI_THREAD();
  if (!account_id || !reply) {
    return JAAL_ERR_INVALID;
  }
  jaal_status status = JAAL_OK;
  auto* vault = VaultForLease(tab, epoch, status);
  if (!vault) {
    return status;
  }
  if (VaultLocked(ProfileOf(vault->web_contents()))) {
    VaultReply(reply, user_data).Run("locked");
    return JAAL_OK;
  }
  return vault->Fill(account_id, submit, VaultReply(reply, user_data));
}

// The caller's own value, such as a code it read from a message, goes into
// one field through the act fill path, and the reply never repeats it.
jaal_status Engine::VaultFillValue(jaal_handle tab, uint64_t epoch,
                                   const char* ref, const char* value,
                                   jaal_browser_reply reply, void* user_data) {
  JAAL_CHECK_UI_THREAD();
  if (!ref || !value || !reply) {
    return JAAL_ERR_INVALID;
  }
  jaal_status status = JAAL_OK;
  auto* vault = VaultForLease(tab, epoch, status);
  if (!vault) {
    return status;
  }
  auto done = VaultReply(reply, user_data);
  if (VaultLocked(ProfileOf(vault->web_contents()))) {
    std::move(done).Run("locked");
    return JAAL_OK;
  }
  // As vault_fill: never a secret over plain HTTP, except to this machine.
  if (!network::IsOriginPotentiallyTrustworthy(
          vault->web_contents()->GetPrimaryMainFrame()->GetLastCommittedOrigin())) {
    std::move(done).Run("wrong_site");
    return JAAL_OK;
  }
  auto* service = BrowserService::FromWebContents(vault->web_contents());
  return service->FillSecret(
      epoch, ref, value,
      base::BindOnce(
          [](VaultTab::Reply done, jaal_status status, std::string json) {
            const auto result = base::JSONReader::ReadDict(json, base::JSON_PARSE_RFC);
            const std::string* stopped =
                result ? result->FindString("stopped") : nullptr;
            if (status != JAAL_OK) {
              std::move(done).Run("failed");
            } else if (!stopped || result->FindBool("typed").value_or(false)) {
              std::move(done).Run("filled");
            } else if (*stopped == "stale_ref" ||
                       *stopped == "unsupported_target") {
              std::move(done).Run(*stopped);
            } else if (*stopped == "lease_unavailable" ||
                       *stopped == "site_changed" || *stopped == "left_site") {
              std::move(done).Run("wrong_site");
            } else {
              std::move(done).Run("failed");
            }
          },
          std::move(done)));
}

jaal_status Engine::VaultClear(jaal_handle tab, uint64_t epoch) {
  JAAL_CHECK_UI_THREAD();
  jaal_status status = JAAL_OK;
  auto* vault = VaultForLease(tab, epoch, status);
  return vault ? vault->Clear() : status;
}

jaal_status Engine::VaultSealState(jaal_handle handle, uint8_t* out_sealed) {
  JAAL_CHECK_UI_THREAD();
  if (!out_sealed) {
    return JAAL_ERR_INVALID;
  }
  auto* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  *out_sealed = VaultTab::IsSealed(tab->GetContents()) ? 1 : 0;
  return JAAL_OK;
}

jaal_status Engine::VaultAuthenticate(jaal_handle handle, const char* reason,
                                      jaal_browser_reply reply,
                                      void* user_data) {
  JAAL_CHECK_UI_THREAD();
  if (!reason || !reply) {
    return JAAL_ERR_INVALID;
  }
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  auto* profile = VaultOwner(window->browser()->GetProfile());
  if (profile->IsOffTheRecord()) {
    return JAAL_ERR_DENIED;
  }
  return jaal::VaultAuthenticate(
      profile, window->GetNativeWindow(), base::UTF8ToUTF16(reason),
      base::BindOnce(
          [](jaal_browser_reply reply, uintptr_t user_data, bool confirmed) {
            const std::string json =
                base::WriteJson(base::DictValue().Set("ok", confirmed))
                    .value_or("{}");
            reply(reinterpret_cast<void*>(user_data), JAAL_OK, json.c_str());
          },
          reply, reinterpret_cast<uintptr_t>(user_data)));
}

jaal_status Engine::VaultLock(jaal_handle handle) {
  JAAL_CHECK_UI_THREAD();
  JaalBrowserWindow* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  auto* profile = VaultOwner(window->browser()->GetProfile());
  if (profile->IsOffTheRecord()) {
    return JAAL_ERR_DENIED;
  }
  LockVault(profile);
  return JAAL_OK;
}

void Engine::LockVault(Profile* profile) {
  VaultSetLocked(profile, true);
  ForEachCurrentBrowserWindowInterfaceOrderedByActivation(
      [&](BrowserWindowInterface* browser) {
        if (VaultOwner(browser->GetProfile()) == profile) {
          if (auto handle =
                  windows_.Find(JaalBrowserWindow::FromBrowser(browser))) {
            PostEvent({.kind = JAAL_EVENT_VAULT_LOCKED, .window = *handle});
          }
        }
        return true;
      });
}

void Engine::WatchScreenLock() {
  if (screen_lock_timer_.IsRunning()) {
    return;
  }
  screen_lock_timer_.Start(
      FROM_HERE, base::Seconds(5), base::BindRepeating([](Engine* engine) {
        const bool locked = ui::CheckIdleStateIsLocked();
        if (locked && !engine->screen_locked_) {
          std::set<Profile*> profiles;
          ForEachCurrentBrowserWindowInterfaceOrderedByActivation(
              [&](BrowserWindowInterface* browser) {
                auto* profile = VaultOwner(browser->GetProfile());
                if (!profile->IsOffTheRecord()) {
                  profiles.insert(profile);
                }
                return true;
              });
          for (auto* profile : profiles) {
            engine->LockVault(profile);
          }
        }
        engine->screen_locked_ = locked;
      }, base::Unretained(this)));
}

jaal_status ApiVaultListAccounts(jaal_handle tab, uint64_t epoch, char* json,
                                 uint32_t json_size, uint32_t* out_size) {
  ScopedApiCall call;
  return Engine::Get().VaultListAccounts(tab, epoch, json, json_size, out_size);
}

jaal_status ApiVaultListLogins(jaal_handle window, char* json,
                               uint32_t json_size, uint32_t* out_size) {
  ScopedApiCall call;
  return Engine::Get().VaultListLogins(window, json, json_size, out_size);
}

jaal_status ApiVaultFill(jaal_handle tab, uint64_t epoch,
                         const char* account_id, uint8_t submit,
                         jaal_browser_reply reply, void* user_data) {
  ScopedApiCall call;
  return Engine::Get().VaultFill(tab, epoch, account_id, submit != 0, reply,
                                 user_data);
}

jaal_status ApiVaultFillValue(jaal_handle tab, uint64_t epoch, const char* ref,
                              const char* value, jaal_browser_reply reply,
                              void* user_data) {
  ScopedApiCall call;
  return Engine::Get().VaultFillValue(tab, epoch, ref, value, reply, user_data);
}

jaal_status ApiVaultClear(jaal_handle tab, uint64_t epoch) {
  ScopedApiCall call;
  return Engine::Get().VaultClear(tab, epoch);
}

jaal_status ApiVaultSealState(jaal_handle tab, uint8_t* out_sealed) {
  ScopedApiCall call;
  return Engine::Get().VaultSealState(tab, out_sealed);
}

jaal_status ApiVaultAuthenticate(jaal_handle window, const char* reason,
                                 jaal_browser_reply reply, void* user_data) {
  ScopedApiCall call;
  return Engine::Get().VaultAuthenticate(window, reason, reply, user_data);
}

jaal_status ApiVaultLock(jaal_handle window) {
  ScopedApiCall call;
  return Engine::Get().VaultLock(window);
}

}  // namespace jaal
