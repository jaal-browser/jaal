#ifndef JAAL_AGENT_FILES_H_
#define JAAL_AGENT_FILES_H_

#include <cstdint>

#include "base/functional/callback.h"
#include "base/memory/weak_ptr.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/browser/web_contents_user_data.h"

namespace blink {
class WebInputEvent;
}

namespace content {
class NavigationHandle;
class RenderFrameHost;
class WebContents;
}

namespace download {
struct DownloadCreateInfo;
}

// Files an agent's pages move between the web and the user's disk. A page
// counts as an agent's from the agent's input until the user's own.
namespace jaal {

class BrowserService;

// A tab that a page an agent drives opened. A link with a target often opens
// one only to download from it, before anything leases it.
class AgentPopup : public content::WebContentsUserData<AgentPopup>,
                   public content::WebContentsObserver {
 public:
  ~AgentPopup() override;

  // The opener's lease epoch for the tab-inserted event, or 0, read once.
  uint64_t TakeEpoch();
  // False once the user has used the tab or navigated it.
  bool agent_drives() const { return agent_drives_; }
  base::WeakPtr<BrowserService> opener() const { return opener_; }

 private:
  friend class content::WebContentsUserData<AgentPopup>;
  AgentPopup(content::WebContents* contents,
             base::WeakPtr<BrowserService> opener,
             uint64_t epoch,
             bool agent_drives);
  WEB_CONTENTS_USER_DATA_KEY_DECL();

  // content::WebContentsObserver:
  void DidOpenRequestedURL(content::WebContents* new_contents,
                           content::RenderFrameHost* source_render_frame_host,
                           const GURL& url,
                           const content::Referrer& referrer,
                           WindowOpenDisposition disposition,
                           ui::PageTransition transition,
                           bool started_from_context_menu,
                           bool renderer_initiated) override;
  void DidGetUserInteraction(const blink::WebInputEvent& event) override;
  void DidFinishNavigation(content::NavigationHandle* navigation) override;
  void RenderFrameDeleted(content::RenderFrameHost* frame) override;

  base::WeakPtr<BrowserService> opener_;
  uint64_t epoch_;
  bool agent_drives_;
};

// The user pressed a key or a button in the page. Input an agent sends
// through DevTools doesn't count.
bool IsUserInput(const blink::WebInputEvent& event);

// The user, not a page or an agent, sent the tab's main frame somewhere.
bool IsUserNavigation(content::NavigationHandle& navigation);

// Keeps the owner of a frame that goes away, since a click can start a
// download and leave the page before the response comes back.
void RememberAgentFrame(content::RenderFrameHost& frame,
                        base::WeakPtr<BrowserService> owner);

// g_jaal_hold_download: a download an agent's page started waits for the
// user, and one nobody can be asked about is dropped.
void HoldAgentDownload(const download::DownloadCreateInfo& info,
                       base::OnceCallback<void(bool allow)> decide);

}  // namespace jaal

#endif  // JAAL_AGENT_FILES_H_
