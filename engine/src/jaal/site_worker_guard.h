#ifndef JAAL_SITE_WORKER_GUARD_H_
#define JAAL_SITE_WORKER_GUARD_H_

#include <cstdint>
#include <map>
#include <set>
#include <string>
#include <utility>
#include <vector>

#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/values.h"
#include "content/public/browser/devtools_agent_host_observer.h"
#include "jaal/browser_request_guard.h"
#include "url/origin.h"

namespace jaal {

// The Fetch sessions on one site's service workers in one profile, shared by
// every guarded tab on that site. A worker serves all of those tabs, so a
// session per tab would ask the user once per tab about the same write, and
// the first tab to leave would let the others' writes out. This guard goes
// with the last tab that joined it.
class SiteWorkerGuard : public FetchGuard,
                        public content::DevToolsAgentHostObserver {
 public:
  static SiteWorkerGuard* Join(BrowserRequestGuard* tab,
                               content::BrowserContext* context,
                               const url::Origin& origin);
  ~SiteWorkerGuard() override;

  // Deletes this when `tab` is the last one. Otherwise the writes it was
  // asking the user about stay held and another tab asks.
  void Leave(BrowserRequestGuard* tab);
  bool Ready() const;

 private:
  // A worker's request, by its target and its DevTools request ID.
  using Request = std::pair<content::DevToolsAgentHost*, std::string>;
  struct Asked {
    raw_ptr<BrowserRequestGuard> tab;
    // An answer to an earlier tab's question must not settle this one.
    uint64_t turn = 0;
    base::DictValue summary;
  };

  SiteWorkerGuard(content::BrowserContext* context, url::Origin origin);

  void AttachWorker(content::DevToolsAgentHost* host);
  void Decide(content::DevToolsAgentHost* host,
              std::string id,
              uint64_t turn,
              bool allow);

  // FetchGuard:
  void Fail() override;
  bool Controlled() const override;
  bool Ask(content::DevToolsAgentHost* host,
           const std::string& id,
           base::DictValue summary) override;

  // content::DevToolsAgentHostObserver:
  void DevToolsAgentHostCreated(content::DevToolsAgentHost* host) override;

  std::vector<raw_ptr<BrowserRequestGuard>> tabs_;
  std::set<std::string> workers_to_attach_;
  std::map<Request, Asked> asked_;
  uint64_t turn_ = 0;
  base::WeakPtrFactory<SiteWorkerGuard> weak_factory_{this};
};

}  // namespace jaal

#endif  // JAAL_SITE_WORKER_GUARD_H_
