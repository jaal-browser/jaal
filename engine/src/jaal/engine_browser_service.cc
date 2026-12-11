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

jaal_status Engine::BrowserLeaseStart(jaal_handle handle,
                                      uint64_t* out_epoch,
                                      bool guarded,
                                      const GURL* initial_url) {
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
      ++browser_lease_epoch_,
      base::BindRepeating(
          [](base::WeakPtr<Engine> engine, jaal_handle tab,
             const jaal_event& event) {
            if (engine) {
              engine->PostEvent({.kind = event.kind,
                                 .tab = tab,
                                 .lease_epoch = event.lease_epoch,
                                 .action_kind = event.action_kind,
                                 .action_phase = event.action_phase,
                                 .action_rect = event.action_rect,
                                 .edit_count = event.edit_count,
                                 .action_ok = event.action_ok != 0});
            }
          },
          weak_factory_.GetWeakPtr(), handle),
      std::move(approval), initial_url);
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

jaal_status Engine::BrowserOpenLeased(jaal_handle window,
                                      const char* url,
                                      jaal_handle* out_tab,
                                      uint64_t* out_epoch) {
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
  const auto lease =
      BrowserLeaseStart(tab, out_epoch, /*guarded=*/true, &target);
  if (lease != JAAL_OK) {
    TabClose(tab);
    return lease;
  }
  *out_tab = tab;
  return JAAL_OK;
}

jaal_status Engine::BrowserApprovalResolve(jaal_handle tab,
                                           uint64_t epoch,
                                           const char* request_id,
                                           bool approve) {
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
      },
      reply, reinterpret_cast<uintptr_t>(user_data));
}

}  // namespace

jaal_status Engine::BrowserLeaseSetOverlay(jaal_handle tab,
                                           uint64_t epoch,
                                           const jaal_agent_overlay* style) {
  auto* service = BrowserServiceForTab(tab);
  return service ? service->SetOverlay(epoch, style) : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserLeaseChanges(jaal_handle tab,
                                        uint64_t epoch,
                                        jaal_browser_reply reply,
                                        void* user_data) {
  if (!reply) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->Changes(epoch, BrowserReply(reply, user_data))
                 : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserLeaseResume(jaal_handle tab,
                                       uint64_t epoch,
                                       uint64_t* out_epoch) {
  if (!out_epoch) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  const auto status =
      service ? service->Resume(epoch, ++browser_lease_epoch_) : JAAL_ERR_GONE;
  if (status == JAAL_OK) {
    *out_epoch = browser_lease_epoch_;
  }
  return status;
}

jaal_status Engine::BrowserSnapshot(jaal_handle tab,
                                    uint64_t epoch,
                                    jaal_browser_reply reply,
                                    void* user_data) {
  if (!reply) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->Snapshot(epoch, BrowserReply(reply, user_data))
                 : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserAct(jaal_handle tab,
                               uint64_t epoch,
                               const char* request,
                               jaal_browser_reply reply,
                               void* user_data) {
  if (!request || !reply) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->Act(epoch, request, BrowserReply(reply, user_data))
                 : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserScreenshot(jaal_handle tab,
                                      uint64_t epoch,
                                      jaal_browser_reply reply,
                                      void* user_data) {
  if (!reply) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->Screenshot(epoch, BrowserReply(reply, user_data))
                 : JAAL_ERR_GONE;
}

jaal_status Engine::BrowserUploadSupply(jaal_handle tab,
                                        uint64_t epoch,
                                        const char* request_id,
                                        const char* paths_json,
                                        jaal_browser_reply reply,
                                        void* user_data) {
  if (!request_id || !paths_json || !reply) {
    return JAAL_ERR_INVALID;
  }
  auto* service = BrowserServiceForTab(tab);
  return service ? service->SupplyFiles(epoch, request_id, paths_json,
                                        BrowserReply(reply, user_data))
                 : JAAL_ERR_GONE;
}

jaal_status ApiBrowserUploadSupply(jaal_handle tab, uint64_t epoch,
                                   const char* request_id,
                                   const char* paths_json,
                                   jaal_browser_reply reply, void* user_data) {
  ScopedApiCall call;
  return Engine::Get().BrowserUploadSupply(tab, epoch, request_id, paths_json,
                                           reply, user_data);
}

jaal_status ApiBrowserLeaseStart(jaal_handle tab, uint64_t* out_epoch) {
  ScopedApiCall call;
  return Engine::Get().BrowserLeaseStart(tab, out_epoch);
}

jaal_status ApiBrowserLeaseStartGuarded(jaal_handle tab, uint64_t* out_epoch) {
  ScopedApiCall call;
  return Engine::Get().BrowserLeaseStart(tab, out_epoch, true);
}

jaal_status ApiBrowserApprovalResolve(jaal_handle tab, uint64_t epoch,
                                      const char* request_id, uint8_t approve) {
  ScopedApiCall call;
  return Engine::Get().BrowserApprovalResolve(tab, epoch, request_id, approve != 0);
}

jaal_status ApiBrowserOpenLeased(jaal_handle window, const char* url,
                                jaal_handle* out_tab, uint64_t* out_epoch) {
  ScopedApiCall call;
  return Engine::Get().BrowserOpenLeased(window, url, out_tab, out_epoch);
}

jaal_status ApiBrowserLeaseEnd(jaal_handle tab, uint64_t epoch) {
  ScopedApiCall call;
  return Engine::Get().BrowserLeaseEnd(tab, epoch);
}

jaal_status ApiBrowserLeaseSetOverlay(jaal_handle tab, uint64_t epoch,
                                      const jaal_agent_overlay* style) {
  ScopedApiCall call;
  return Engine::Get().BrowserLeaseSetOverlay(tab, epoch, style);
}

jaal_status ApiBrowserLeaseChanges(jaal_handle tab, uint64_t epoch,
                                    jaal_browser_reply reply, void* user_data) {
  ScopedApiCall call;
  return Engine::Get().BrowserLeaseChanges(tab, epoch, reply, user_data);
}

jaal_status ApiBrowserLeaseResume(jaal_handle tab, uint64_t epoch,
                                   uint64_t* out_epoch) {
  ScopedApiCall call;
  return Engine::Get().BrowserLeaseResume(tab, epoch, out_epoch);
}

jaal_status ApiBrowserLeasePause(jaal_handle tab, uint64_t epoch) {
  ScopedApiCall call;
  return Engine::Get().BrowserLeasePause(tab, epoch);
}

jaal_status ApiBrowserSnapshot(jaal_handle tab, uint64_t epoch,
                                jaal_browser_reply reply, void* user_data) {
  ScopedApiCall call;
  return Engine::Get().BrowserSnapshot(tab, epoch, reply, user_data);
}

jaal_status ApiBrowserScreenshot(jaal_handle tab, uint64_t epoch,
                                jaal_browser_reply reply, void* user_data) {
  ScopedApiCall call;
  return Engine::Get().BrowserScreenshot(tab, epoch, reply, user_data);
}

jaal_status ApiBrowserAct(jaal_handle tab, uint64_t epoch, const char* request,
                           jaal_browser_reply reply, void* user_data) {
  ScopedApiCall call;
  return Engine::Get().BrowserAct(tab, epoch, request, reply, user_data);
}

}  // namespace jaal
