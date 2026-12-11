#include <algorithm>
#include <memory>
#include <string>
#include <utility>

#include "base/functional/bind.h"
#include "base/json/json_writer.h"
#include "base/task/single_thread_task_runner.h"
#include "base/uuid.h"
#include "jaal/agent_files.h"
#include "jaal/agent_overlay.h"
#include "jaal/browser_request_guard.h"
#include "jaal/browser_service.h"
#include "jaal/browser_service_protocol.h"

namespace jaal {
using namespace browser_service_protocol;

namespace {

base::DictValue RectJson(jaal_rect rect) {
  return base::DictValue().Set("x", rect.x).Set("y", rect.y)
      .Set("width", rect.width).Set("height", rect.height);
}

}  // namespace

// Adds the ID, and the button whose click led to the request.
base::DictValue BrowserService::Describe(base::DictValue request) {
  request.Set("id", base::Uuid::GenerateRandomV4().AsLowercaseString());
  if (!request.Find("kind")) {
    request.Set("kind", "request");
  }
  const bool click =
      action_dispatched_ && actions_[action_index_].type == "click";
  request.Set("submitter_rect", RectJson(click ? action_rect_ : jaal_rect{}));
  if (action_index_ < actions_.size() && actions_[action_index_].type == "click") {
    const auto target = tree_.nodes.find(actions_[action_index_].ref);
    if (target != tree_.nodes.end() && Text(target->second.json, "role") == "button") {
      request.Set("button", Text(target->second.json, "name"));
    }
  }
  return request;
}

bool BrowserService::HoldApproval(base::DictValue request,
                                  ApprovalDecision decision) {
  if (!epoch_ || !approval_event_ || approvals_.size() >= 32 ||
      !request_guard_ || !request_guard_->Ready()) {
    return false;
  }
  request = Describe(std::move(request));
  std::string id(Text(request, "id"));
  std::string payload;
  if (!base::JSONWriter::Write(request, &payload)) {
    return false;
  }
  if (overlay_ && action_dispatched_ && actions_[action_index_].type == "click") {
    overlay_->Target(action_rect_, false, true);
  }
  auto approval = std::make_unique<PendingApproval>();
  approval->decision = std::move(decision);
  approval->timeout.Start(
      FROM_HERE, base::Minutes(10),
      base::BindOnce(
          [](BrowserService* service, uint64_t epoch, std::string id) {
            if (service->ResolveApproval(epoch, id, false) == JAAL_OK) {
              std::string payload;
              if (base::JSONWriter::Write(
                      base::DictValue().Set("id", id).Set("outcome", "timed_out"),
                      &payload)) {
                service->approval_event_.Run(epoch, std::move(payload));
              }
            }
          },
          base::Unretained(this), epoch_, id));
  approvals_.emplace(std::move(id), std::move(approval));
  if (!actions_.empty()) {
    FinishBatch("approval_required");
  }
  approval_event_.Run(epoch_, std::move(payload));
  return true;
}

void BrowserService::ReportRefused(base::DictValue request,
                                   std::string_view reason) {
  // A running batch says so in its reply too.
  NoteBlockedNavigation(Text(request, "kind"));
  if (epoch_ && approval_event_) {
    request = Describe(std::move(request));
    request.Set("outcome", "refused");
    request.Set("reason", reason);
    std::string payload;
    if (base::JSONWriter::Write(request, &payload)) {
      approval_event_.Run(epoch_, std::move(payload));
    }
  }
  if (OpenedNoPage()) {
    opened_download_.Start(FROM_HERE, base::TimeDelta(), this,
                           &BrowserService::EndUnopened);
  }
}

jaal_status BrowserService::ResolveApproval(uint64_t epoch,
                                            std::string_view id,
                                            bool approve) {
  if (!epoch_ || epoch != epoch_) {
    return JAAL_ERR_GONE;
  }
  const auto found = approvals_.find(id);
  if (found == approvals_.end()) {
    return JAAL_ERR_GONE;
  }
  auto decision = std::move(found->second->decision);
  approvals_.erase(found);
  if (overlay_ && approvals_.empty()) {
    overlay_->Target(action_rect_, false, false);
  }
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE,
      base::BindOnce(
          [](base::WeakPtr<BrowserService> service, uint64_t epoch, bool approve,
             ApprovalDecision decision) {
            std::move(decision).Run(approve && service &&
                                    service->epoch_ == epoch);
            if (service && service->epoch_ == epoch && service->OpenedNoPage()) {
              service->EndUnopened();
            }
          },
          approval_weak_factory_.GetWeakPtr(), epoch, approve, std::move(decision)));
  return JAAL_OK;
}

bool BrowserService::AgentDrives(base::TimeDelta grace) const {
  return agent_drives_ || (epoch_ && !last_input_.is_null() &&
                           base::TimeTicks::Now() - last_input_ < grace);
}

bool BrowserService::UserWentTo(const GURL& url) const {
  return !epoch_ && user_url_.is_valid() && user_url_.host() == url.host();
}

bool BrowserService::OpenedNoPage() const {
  return epoch_ && initial_url_.is_valid() && !initial_navigation_.IsRunning() &&
         !navigation_ && !opening_navigation_;
}

void BrowserService::EndUnopened() {
  if (approvals_.empty()) {
    EndLease(JAAL_ERR_DENIED);
  }
}

void BrowserService::RenderFrameDeleted(content::RenderFrameHost* frame) {
  if (agent_drives_) {
    RememberAgentFrame(*frame, AsWeakPtr());
  }
}

}  // namespace jaal
