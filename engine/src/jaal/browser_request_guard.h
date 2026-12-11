#ifndef JAAL_BROWSER_REQUEST_GUARD_H_
#define JAAL_BROWSER_REQUEST_GUARD_H_

#include <cstdint>
#include <functional>
#include <map>
#include <set>
#include <string>
#include <string_view>

#include "base/containers/span.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/values.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/devtools_agent_host_client.h"
#include "content/public/browser/devtools_agent_host_observer.h"
#include "url/gurl.h"
#include "url/origin.h"

namespace content {
class BrowserContext;
class WebContents;
}  // namespace content

namespace jaal {

class BrowserService;

// Whether an agent's DevTools session may stay attached while its tab or one
// of its frames loads `url`. Chromium asks on every navigation request,
// iframes and redirects included, and force-detaches a session that answers
// no. Site policy for leases lives in BrowserService's navigation observers,
// so this refuses only pages no agent may touch, like Chrome's extension
// debugger (ExtensionMayAttachToURL in debugger_api.cc).
bool AgentMayAttachToURL(const GURL& url, bool is_webui);

// The privileged Fetch session is separate from the page observation and input
// session. Neither the agent nor the action parser can send Fetch commands.
class BrowserRequestGuard : public content::DevToolsAgentHostClient,
                            public content::DevToolsAgentHostObserver {
 public:
  BrowserRequestGuard(BrowserService& service,
                      content::WebContents& contents,
                      url::Origin origin);
  ~BrowserRequestGuard() override;

  void Start();
  bool Ready() const;
  // Another lease already guards this site, so this guard never gets ready.
  bool Failed() const { return failed_; }
  void DenyHeldRequests();

 private:
  // Marks the guard failed and tells the service, which ends the lease.
  void Fail();
  struct Target {
    scoped_refptr<content::DevToolsAgentHost> host;
    int enable_id = 0;
    bool ready = false;
    std::set<std::string, std::less<>> held;
  };

  bool Attach(content::DevToolsAgentHost* host);
  void ObserveWorker(content::DevToolsAgentHost* host);
  void AttachWorker(content::DevToolsAgentHost* host);
  void RequestPaused(content::DevToolsAgentHost* host,
                     bool controlled,
                     base::DictValue params);
  void Resolve(content::DevToolsAgentHost* host, std::string id, bool allow);
  void Send(content::DevToolsAgentHost* host,
            int id,
            std::string_view method,
            base::DictValue params);

  void DispatchProtocolMessage(content::DevToolsAgentHost* host,
                               base::span<const uint8_t> message) override;
  void AgentHostClosed(content::DevToolsAgentHost* host) override;
  bool MayAttachToURL(const GURL& url, bool is_webui) override;
  bool IsTrusted() override;
  bool MayReadLocalFiles() override;
  bool MayWriteLocalFiles() override;
  void DevToolsAgentHostCreated(content::DevToolsAgentHost* host) override;

  const raw_ptr<BrowserService> service_;
  const raw_ptr<content::BrowserContext> context_;
  const scoped_refptr<content::DevToolsAgentHost> page_;
  const url::Origin origin_;
  std::map<content::DevToolsAgentHost*, Target> targets_;
  std::set<std::string> workers_to_attach_;
  int sequence_ = 0;
  bool observing_ = false;
  bool failed_ = false;
  base::WeakPtrFactory<BrowserRequestGuard> weak_factory_{this};
};

}  // namespace jaal

#endif  // JAAL_BROWSER_REQUEST_GUARD_H_
