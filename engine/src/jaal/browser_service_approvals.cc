#include <algorithm>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "base/files/file.h"
#include "base/files/file_util.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/task/single_thread_task_runner.h"
#include "base/task/thread_pool.h"
#include "base/uuid.h"
#include "content/public/browser/page.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/web_contents.h"
#include "jaal/agent_files.h"
#include "jaal/agent_overlay.h"
#include "jaal/browser_request_guard.h"
#include "jaal/browser_service.h"
#include "jaal/browser_service_protocol.h"
#include "net/base/schemeful_site.h"
#include "url/origin.h"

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
                                  ApprovalDecision decision,
                                  content::WeakDocumentPtr document) {
  return Hold(std::move(request), std::move(decision), nullptr,
              std::move(document));
}

bool BrowserService::HoldUpload(base::DictValue request,
                                scoped_refptr<FileRequest> files) {
  auto cancel =
      base::BindOnce([](scoped_refptr<FileRequest> files, bool) {
        files->Cancel();
      }, files);
  auto document = files->document();
  return Hold(std::move(request), std::move(cancel), std::move(files),
              std::move(document));
}

bool BrowserService::Hold(base::DictValue request,
                          ApprovalDecision decision,
                          scoped_refptr<FileRequest> files,
                          content::WeakDocumentPtr document) {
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
  approval->files = std::move(files);
  approval->of_document = document.AsRenderFrameHostIfValid() != nullptr;
  approval->document = std::move(document);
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
  if (capturing_ && (approval->files || web_contents()->GetVisibility() !=
                                            content::Visibility::VISIBLE)) {
    Finish(JAAL_ERR_CANCELLED);
  }
  approvals_.emplace(std::move(id), std::move(approval));
  if (!actions_.empty()) {
    FinishBatch("approval_required");
  } else if (reply_ && !capturing_) {
    // A snapshot waiting for a deferred form cannot finish until the user
    // answers. Let the UI retry it instead of timing out the whole lease.
    Finish(JAAL_ERR_DENIED);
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
  // Only SupplyFiles can say yes to an upload.
  if (approve && found->second->files) {
    return JAAL_ERR_INVALID;
  }
  auto decision = std::move(Take(id)->decision);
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

std::unique_ptr<BrowserService::PendingApproval> BrowserService::Take(
    std::string_view id) {
  const auto found = approvals_.find(id);
  auto approval = std::move(found->second);
  approvals_.erase(found);
  if (overlay_ && approvals_.empty()) {
    overlay_->Target(action_rect_, false, false);
  }
  return approval;
}

void BrowserService::DropApprovals(bool all) {
  std::vector<std::string> gone;
  for (const auto& [id, approval] : approvals_) {
    const auto* frame = approval->document.AsRenderFrameHostIfValid();
    // A page in the back/forward cache is alive and can take no answer.
    if (all || (approval->of_document && (!frame || !frame->IsActive()))) {
      gone.push_back(id);
    }
  }
  for (const auto& id : gone) {
    std::string payload;
    if (ResolveApproval(epoch_, id, false) == JAAL_OK &&
        base::JSONWriter::Write(
            base::DictValue().Set("id", id).Set("outcome", "page_gone"),
            &payload)) {
      approval_event_.Run(epoch_, std::move(payload));
    }
  }
}

jaal_status BrowserService::SupplyFiles(uint64_t epoch,
                                        std::string_view id,
                                        std::string_view paths,
                                        Reply reply) {
  if (!epoch_ || epoch != epoch_) {
    return JAAL_ERR_GONE;
  }
  const auto held = approvals_.find(id);
  if (held == approvals_.end()) {
    return JAAL_ERR_GONE;
  }
  constexpr size_t kMaxFiles = 100;
  const auto json = base::JSONReader::Read(paths, base::JSON_PARSE_RFC);
  const auto* list = json ? json->GetIfList() : nullptr;
  if (!held->second->files || !list || list->empty() ||
      list->size() > (held->second->files->multiple() ? kMaxFiles : 1)) {
    return JAAL_ERR_INVALID;
  }
  std::vector<base::FilePath> files;
  for (const auto& item : *list) {
    const auto* path = item.GetIfString();
    files.push_back(path ? base::FilePath::FromUTF8Unsafe(*path)
                         : base::FilePath());
    if (!files.back().IsAbsolute() || files.back().ReferencesParent()) {
      return JAAL_ERR_INVALID;
    }
  }
  auto check = base::BindOnce(
      [](const std::vector<base::FilePath>& files) {
        return std::ranges::all_of(files, [](const base::FilePath& file) {
          base::File::Info info;
          return base::GetFileInfo(file, &info) && !info.is_directory;
        });
      },
      files);
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, {base::MayBlock(), base::TaskPriority::USER_VISIBLE},
      std::move(check),
      base::BindOnce(
          [](base::WeakPtr<BrowserService> service, uint64_t epoch,
             std::string id, std::vector<base::FilePath> files, Reply reply,
             bool found) {
            if (service) {
              service->OnFilesChecked(epoch, std::move(id), std::move(files),
                                      std::move(reply), found);
            } else {
              std::move(reply).Run(JAAL_ERR_GONE, {});
            }
          },
          approval_weak_factory_.GetWeakPtr(), epoch, std::string(id),
          std::move(files), std::move(reply)));
  return JAAL_OK;
}

void BrowserService::OnFilesChecked(uint64_t epoch,
                                    std::string id,
                                    std::vector<base::FilePath> files,
                                    Reply reply,
                                    bool found) {
  // The lease or the request can end while the disk answers.
  if (!epoch_ || epoch != epoch_ || !approvals_.contains(id)) {
    std::move(reply).Run(JAAL_ERR_GONE, {});
    return;
  }
  if (!found) {
    std::move(reply).Run(JAAL_OK, R"({"status":"missing_file"})");
    return;
  }
  if (!Take(id)->files->Supply(files)) {
    std::move(reply).Run(JAAL_ERR_GONE, {});
    return;
  }
  std::move(reply).Run(JAAL_OK, R"({"status":"supplied"})");
}

bool BrowserService::AgentDrives(base::TimeDelta grace) const {
  return agent_drives_ || (epoch_ && !last_input_.is_null() &&
                           base::TimeTicks::Now() - last_input_ < grace);
}

bool BrowserService::UserWentTo(const GURL& url) const {
  return (!epoch_ || paused_) && user_url_.is_valid() &&
         user_url_.host() == url.host();
}

bool BrowserService::LeavingFor(const GURL& url) const {
  return leaving_ && net::SchemefulSite::IsSameSite(
                         url::Origin::Create(url),
                         url::Origin::Create(leaving_for_));
}

bool BrowserService::ActedRecently() const {
  return agent_drives_ ||
         (!last_input_.is_null() &&
          base::TimeTicks::Now() - last_input_ < kAgentDownloadGrace);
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

void BrowserService::PrimaryPageWillBeDeactivated(content::Page& page) {
  // The user can take the tab over and leave before the agent's download
  // answers, and the old page can live on in the back/forward cache.
  if (ActedRecently()) {
    page.GetMainDocument().ForEachRenderFrameHost(
        [this](content::RenderFrameHost* frame) {
          RememberAgentFrame(*frame, AsWeakPtr());
        });
  }
}

}  // namespace jaal
