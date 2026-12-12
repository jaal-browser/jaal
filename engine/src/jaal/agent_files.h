#ifndef JAAL_AGENT_FILES_H_
#define JAAL_AGENT_FILES_H_

#include <cstdint>
#include <vector>

#include "base/functional/callback.h"
#include "base/memory/ref_counted.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/time/time.h"
#include "content/public/browser/weak_document_ptr.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/browser/web_contents_user_data.h"
#include "third_party/blink/public/mojom/choosers/file_chooser.mojom-forward.h"

namespace blink {
class WebInputEvent;
}

namespace base {
class FilePath;
}

namespace content {
class FileSelectListener;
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

// An agent's click can start a download whose response comes after the user
// has taken the tab over.
inline constexpr auto kAgentDownloadGrace = base::Seconds(10);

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

// A page's open request for files. It ends once, with the files the user chose
// or with none. The page hears the same as from Chrome's own file dialog.
class FileRequest : public base::RefCounted<FileRequest> {
 public:
  FileRequest(scoped_refptr<content::FileSelectListener> listener,
              content::WeakDocumentPtr document,
              bool multiple);

  bool multiple() const { return multiple_; }
  const content::WeakDocumentPtr& document() const { return document_; }
  // False when the page that asked is gone.
  bool Supply(const std::vector<base::FilePath>& files);
  void Cancel();

 private:
  friend class base::RefCounted<FileRequest>;
  ~FileRequest();

  scoped_refptr<content::FileSelectListener> listener_;
  const content::WeakDocumentPtr document_;
  const bool multiple_;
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

// g_jaal_run_file_chooser: true when an agent's page asked for files. No
// dialog opens; the user picks the files in jaal or the page gets none.
bool RunAgentFileChooser(content::RenderFrameHost* frame,
                         scoped_refptr<content::FileSelectListener>& listener,
                         const blink::mojom::FileChooserParams& params);

// g_jaal_refuse_file_picker: the File System Access pickers give a page
// lasting access to files and folders, so an agent's page gets none.
bool RefuseAgentFilePicker(content::RenderFrameHost* frame);

}  // namespace jaal

#endif  // JAAL_AGENT_FILES_H_
