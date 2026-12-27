#include "jaal/site_worker_guard.h"

#include <algorithm>
#include <memory>
#include <tuple>

#include "base/functional/bind.h"
#include "base/memory/ptr_util.h"
#include "base/no_destructor.h"
#include "base/task/single_thread_task_runner.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/devtools_agent_host.h"
#include "jaal/browser_service.h"
#include "jaal/fetch_detach_policy.h"
#include "url/gurl.h"

namespace jaal {
namespace {

using Site = std::pair<const content::BrowserContext*, url::Origin>;

auto& Guards() {
  static base::NoDestructor<std::map<Site, std::unique_ptr<SiteWorkerGuard>>>
      guards;
  return *guards;
}

}  // namespace

// static
SiteWorkerGuard* SiteWorkerGuard::Join(BrowserRequestGuard* tab,
                                       content::BrowserContext* context,
                                       const url::Origin& origin) {
  auto& guard = Guards()[{context, origin}];
  if (!guard) {
    guard = base::WrapUnique(new SiteWorkerGuard(context, origin));
  }
  guard->tabs_.push_back(tab);
  return guard.get();
}

SiteWorkerGuard::SiteWorkerGuard(content::BrowserContext* context,
                                 url::Origin origin)
    : FetchGuard(context, std::move(origin)) {
  failed_ = !content::BeginGuardingServiceWorkers(context_, origin_);
  content::DevToolsAgentHost::AddObserver(this);
}

SiteWorkerGuard::~SiteWorkerGuard() {
  content::DevToolsAgentHost::RemoveObserver(this);
  Release();
  content::EndGuardingServiceWorkers(context_, origin_);
}

void SiteWorkerGuard::Leave(BrowserRequestGuard* tab) {
  std::erase(tabs_, tab);
  if (tabs_.empty()) {
    Guards().erase({context_, origin_});
    return;
  }
  std::vector<std::pair<Request, base::DictValue>> orphans;
  for (auto& [request, asked] : asked_) {
    if (asked.tab == tab) {
      orphans.emplace_back(request, std::move(asked.summary));
    }
  }
  for (auto& [request, summary] : orphans) {
    asked_.erase(request);
    if (!Ask(request.first, request.second, std::move(summary))) {
      Resolve(request.first, request.second, false);
    }
  }
}

bool SiteWorkerGuard::Ready() const {
  return !failed_ && workers_to_attach_.empty() && TargetsReady();
}

void SiteWorkerGuard::DevToolsAgentHostCreated(
    content::DevToolsAgentHost* host) {
  if (host->GetType() != content::DevToolsAgentHost::kTypeServiceWorker ||
      host->GetBrowserContext() != context_ ||
      url::Origin::Create(host->GetURL()) != origin_ || Attached(host) ||
      !workers_to_attach_.insert(host->GetId()).second) {
    return;
  }
  // Creation notifications can arrive inside the worker host constructor,
  // before Chromium binds its factory updater. Attach on the next UI task.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE,
      base::BindOnce(&SiteWorkerGuard::AttachWorker, weak_factory_.GetWeakPtr(),
                     base::RetainedRef(host)));
}

void SiteWorkerGuard::AttachWorker(content::DevToolsAgentHost* host) {
  if (workers_to_attach_.erase(host->GetId()) &&
      (host->GetBrowserContext() != context_ || !Attach(host))) {
    Fail();
  }
}

void SiteWorkerGuard::Fail() {
  failed_ = true;
  // Each tab ends its lease on a later task, so none leaves in this loop.
  for (BrowserRequestGuard* tab : tabs_) {
    tab->Fail();
  }
}

bool SiteWorkerGuard::Controlled() const {
  return std::ranges::any_of(
      tabs_, [](const BrowserRequestGuard* tab) { return tab->Controlled(); });
}

bool SiteWorkerGuard::Ask(content::DevToolsAgentHost* host,
                          const std::string& id,
                          base::DictValue summary) {
  summary.Set("worker", host->GetURL().spec());
  // A worker doesn't say which tab its write serves. The tab an agent acted
  // in last is the likeliest, and one the user took over comes last.
  std::vector<BrowserRequestGuard*> order(tabs_.begin(), tabs_.end());
  std::ranges::stable_sort(order, std::ranges::greater(), [](const auto* tab) {
    return std::tuple(tab->Controlled(), tab->service_->last_input());
  });
  for (BrowserRequestGuard* tab : order) {
    const uint64_t turn = ++turn_;
    if (tab->service_->HoldApproval(
            summary.Clone(),
            base::BindOnce(&SiteWorkerGuard::Decide, weak_factory_.GetWeakPtr(),
                           base::RetainedRef(host), id, turn))) {
      asked_.insert_or_assign({host, id}, Asked{tab, turn, std::move(summary)});
      return true;
    }
  }
  return false;
}

void SiteWorkerGuard::Decide(content::DevToolsAgentHost* host,
                             std::string id,
                             uint64_t turn,
                             bool allow) {
  const auto asked = asked_.find({host, id});
  if (asked == asked_.end() || asked->second.turn != turn) {
    return;
  }
  asked_.erase(asked);
  Resolve(host, std::move(id), allow);
}

}  // namespace jaal
