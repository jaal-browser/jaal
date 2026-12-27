#ifndef JAAL_BROWSER_REQUEST_GUARD_H_
#define JAAL_BROWSER_REQUEST_GUARD_H_

#include <cstdint>
#include <functional>
#include <map>
#include <optional>
#include <set>
#include <string>
#include <string_view>

#include "base/containers/span.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/time/time.h"
#include "base/values.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/devtools_agent_host_client.h"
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

// A privileged Fetch client. It pauses the requests of the targets it attaches
// to and answers each one once. It is separate from the page observation and
// input session: neither the agent nor the action parser can send Fetch
// commands.
class FetchGuard : public content::DevToolsAgentHostClient {
 public:
  ~FetchGuard() override;

  bool Failed() const { return failed_; }

 protected:
  FetchGuard(content::BrowserContext* context, url::Origin origin);

  // A subclass calls this before it goes: denies every held request, then
  // detaches. The fail-closed policy blocks one still on its way here.
  void Release();
  bool Attach(content::DevToolsAgentHost* host);
  bool Attached(content::DevToolsAgentHost* host) const;
  bool TargetsReady() const;
  void Resolve(content::DevToolsAgentHost* host, std::string id, bool allow);

  // Stops guarding for good. Every lease that relied on this guard ends.
  virtual void Fail() = 0;
  // Whether an agent drives the target now, so its writes need approval.
  virtual bool Controlled() const = 0;
  // Asks the user about a paused write. False when nobody can be asked.
  virtual bool Ask(content::DevToolsAgentHost* host,
                   const std::string& id,
                   base::DictValue summary) = 0;
  // The guarded site `url` is on, or nothing when its writes go out unasked.
  virtual std::optional<url::Origin> SiteOf(const GURL& url) const;
  // The target is about to move to the site `url` is on, so the request waits.
  virtual bool MovingTo(const GURL& url) const;

  const raw_ptr<content::BrowserContext> context_;
  url::Origin origin_;
  bool failed_ = false;

 private:
  struct Target {
    scoped_refptr<content::DevToolsAgentHost> host;
    int enable_id = 0;
    bool ready = false;
    std::set<std::string, std::less<>> held;
  };

  void RequestPaused(content::DevToolsAgentHost* host,
                     bool controlled,
                     base::DictValue params);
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

  std::map<content::DevToolsAgentHost*, Target> targets_;
  int sequence_ = 0;
  base::WeakPtrFactory<FetchGuard> weak_factory_{this};
};

class SiteWorkerGuard;

// One leased tab's guard: its page's own Fetch session, and a share of the
// site's SiteWorkerGuard.
class BrowserRequestGuard : public FetchGuard {
 public:
  BrowserRequestGuard(BrowserService& service,
                      content::WebContents& contents,
                      url::Origin origin);
  ~BrowserRequestGuard() override;

  void Start();
  bool Ready() const;
  // The page went to another site, and its lease with it.
  void MoveTo(const url::Origin& origin);

 private:
  friend class SiteWorkerGuard;

  // FetchGuard:
  void Fail() override;
  bool Controlled() const override;
  bool Ask(content::DevToolsAgentHost* host,
           const std::string& id,
           base::DictValue summary) override;
  std::optional<url::Origin> SiteOf(const GURL& url) const override;
  bool MovingTo(const GURL& url) const override;

  const raw_ptr<BrowserService> service_;
  const scoped_refptr<content::DevToolsAgentHost> page_;
  raw_ptr<SiteWorkerGuard> workers_ = nullptr;
  // The site the page left, whose last writes can still arrive.
  url::Origin left_;
  base::TimeTicks left_at_;
  base::WeakPtrFactory<BrowserRequestGuard> weak_factory_{this};
};

}  // namespace jaal

#endif  // JAAL_BROWSER_REQUEST_GUARD_H_
