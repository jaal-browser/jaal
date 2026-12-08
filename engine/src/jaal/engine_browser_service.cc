#include "jaal/engine.h"

#include <utility>

#include "base/functional/bind.h"
#include "components/tabs/public/tab_interface.h"
#include "jaal/browser_service.h"
#include "url/gurl.h"

namespace jaal {

BrowserService* Engine::BrowserServiceForTab(jaal_handle handle) {
  auto* tab = tabs_.Get(handle);
  return tab ? BrowserService::FromWebContents(tab->GetContents()) : nullptr;
}

jaal_status Engine::BrowserLeaseStart(jaal_handle handle, uint64_t* out_epoch,
                                      bool guarded, const GURL* initial_url) {
  if (!out_epoch) {
    return JAAL_ERR_INVALID;
  }
  auto* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  if (tab->IsBlocked()) {
    return JAAL_ERR_DENIED;
  }
  auto* contents = tab->GetContents();
  BrowserService::ApprovalEvent approval;
  if (guarded) {
    approval = base::BindRepeating(
        [](base::WeakPtr<Engine> engine, jaal_handle tab, uint64_t epoch,
           std::string summary) {
          if (engine) {
            engine->PostEvent({.kind = JAAL_EVENT_BROWSER_APPROVAL,
                               .tab = tab,
                               .url = std::move(summary),
                               .lease_epoch = epoch});
          }
        },
        weak_factory_.GetWeakPtr(), handle);
  }
  BrowserService::CreateForWebContents(contents);
  const auto status = BrowserService::FromWebContents(contents)->Start(
      ++browser_lease_epoch_, base::BindRepeating(
          [](base::WeakPtr<Engine> engine, jaal_handle tab, jaal_event_kind kind,
             uint64_t epoch) {
            if (engine) {
              engine->PostEvent({.kind = kind, .tab = tab, .lease_epoch = epoch});
            }
          }, weak_factory_.GetWeakPtr(), handle), std::move(approval), initial_url);
  if (status == JAAL_OK) {
    *out_epoch = browser_lease_epoch_;
  }
  return status;
}

jaal_status Engine::BrowserLeaseEnd(jaal_handle tab, uint64_t epoch) {
  auto* service = BrowserServiceForTab(tab);
  return service ? service->End(epoch) : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserLeasePause(jaal_handle tab, uint64_t epoch) {
  auto* service = BrowserServiceForTab(tab);
  return service ? service->Pause(epoch) : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserOpenLeased(jaal_handle window, const char* url,
                                    jaal_handle* out_tab, uint64_t* out_epoch) {
  if (!url || !out_tab || !out_epoch) {
    return JAAL_ERR_INVALID;
  }
  const GURL target(url);
  if (!target.is_valid() || !target.SchemeIsHTTPOrHTTPS() ||
      target.has_username() || target.has_password()) {
    return JAAL_ERR_INVALID;
  }
  jaal_handle tab = {};
  const auto open = TabOpen(window, "about:blank", false, &tab);
  if (open != JAAL_OK) {
    return open;
  }
  const auto lease = BrowserLeaseStart(tab, out_epoch, /*guarded=*/true, &target);
  if (lease != JAAL_OK) {
    TabClose(tab);
    return lease;
  }
  *out_tab = tab;
  return JAAL_OK;
}

jaal_status Engine::BrowserApprovalResolve(jaal_handle tab, uint64_t epoch,
                                          const char* request_id, bool approve) {
  if (!request_id) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->ResolveApproval(epoch, request_id, approve)
                 : JAAL_ERR_GONE;
}

namespace {

BrowserService::Reply BrowserReply(jaal_browser_reply reply, void* user_data) {
  return base::BindOnce(
      [](jaal_browser_reply reply, uintptr_t user_data, jaal_status status,
         std::string json) {
        reply(reinterpret_cast<void*>(user_data), status,
              status == JAAL_OK ? json.c_str() : nullptr);
      }, reply, reinterpret_cast<uintptr_t>(user_data));
}

}  // namespace

jaal_status Engine::BrowserSnapshot(jaal_handle tab, uint64_t epoch,
                                    jaal_browser_reply reply, void* user_data) {
  if (!reply) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->Snapshot(epoch, BrowserReply(reply, user_data))
                 : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserAct(jaal_handle tab, uint64_t epoch,
                               const char* request, jaal_browser_reply reply,
                               void* user_data) {
  if (!request || !reply) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->Act(epoch, request, BrowserReply(reply, user_data))
                 : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserScreenshot(jaal_handle tab, uint64_t epoch,
                                      jaal_browser_reply reply,
                                      void* user_data) {
  if (!reply) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->Screenshot(epoch, BrowserReply(reply, user_data))
                 : JAAL_ERR_GONE;
}

}  // namespace jaal
