#ifndef JAAL_BROWSER_SERVICE_H_
#define JAAL_BROWSER_SERVICE_H_

#include <cstdint>
#include <deque>
#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <string_view>
#include <vector>

#include "base/containers/span.h"
#include "base/files/file_path.h"
#include "base/functional/callback.h"
#include "base/functional/callback_helpers.h"
#include "base/memory/scoped_refptr.h"
#include "base/memory/weak_ptr.h"
#include "base/time/time.h"
#include "base/timer/timer.h"
#include "base/values.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/devtools_agent_host_client.h"
#include "content/public/browser/weak_document_ptr.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/browser/web_contents_user_data.h"
#include "jaal/public/jaal_engine.h"
#include "url/origin.h"
#include "url/gurl.h"

namespace jaal {

class BrowserRequestGuard;
class FileRequest;
class JaalAgentOverlay;

// A single lease and its in-process page session. WebContents owns the
// service so discarding or replacing the contents also ends the lease.
class BrowserService : public content::WebContentsUserData<BrowserService>,
                       public content::WebContentsObserver,
                       public content::DevToolsAgentHostClient {
 public:
  using LeaseEvent = base::RepeatingCallback<void(const jaal_event&)>;
  using Reply = base::OnceCallback<void(jaal_status, std::string)>;
  using ApprovalEvent = base::RepeatingCallback<void(uint64_t, std::string)>;
  using ApprovalDecision = base::OnceCallback<void(bool)>;

  ~BrowserService() override;

  jaal_status Start(uint64_t epoch, LeaseEvent event,
                    ApprovalEvent approval_event = {},
                    const GURL* initial_url = nullptr);
  jaal_status End(uint64_t epoch);
  jaal_status Pause(uint64_t epoch);
  jaal_status Resume(uint64_t epoch, uint64_t new_epoch);
  jaal_status Changes(uint64_t epoch, Reply reply);
  jaal_status SetOverlay(uint64_t epoch, const jaal_agent_overlay* style);
  void UpdateOverlay();
  jaal_status Snapshot(uint64_t epoch, Reply reply);
  jaal_status Screenshot(uint64_t epoch, Reply reply);
  jaal_status Act(uint64_t epoch, std::string_view request, Reply reply);
  // Types `value` into the text field `ref` names, password fields too, as
  // one fill action. Snapshots mask the field until the page changes.
  jaal_status FillSecret(uint64_t epoch,
                         std::string ref,
                         std::string value,
                         Reply reply);
  // The service stays attached to WebContents after a lease ends.
  bool HasLease() const { return epoch_ != 0; }
  bool RequiresApproval() const;
  // browser_service_approvals.cc: everything that waits for the user's answer.
  // False when nobody can be asked; `decision` is dropped without running.
  // With a `document`, the request is withdrawn when that document goes.
  bool HoldApproval(base::DictValue request,
                    ApprovalDecision decision,
                    content::WeakDocumentPtr document = {});
  // Asks for files instead, which SupplyFiles gives to the page.
  bool HoldUpload(base::DictValue request, scoped_refptr<FileRequest> files);
  // Gives a held upload the files the user chose for it. `paths` is a JSON
  // array of absolute paths.
  jaal_status SupplyFiles(uint64_t epoch, std::string_view id,
                          std::string_view paths, Reply reply);
  // Tells the app about something the agent started that was never held.
  void ReportRefused(base::DictValue request, std::string_view reason);
  jaal_status ResolveApproval(uint64_t epoch, std::string_view id,
                              bool approve);
  // What the page does now is the agent's doing: it acted here since the user
  // last did, or within `grace` while its lease lives.
  bool AgentDrives(base::TimeDelta grace = {}) const;
  // While no agent holds the tab, the user last sent it to this URL's host
  // and no page has loaded since.
  bool UserWentTo(const GURL& url) const;
  // The page is on its way to another site and `url` is on that site.
  bool LeavingFor(const GURL& url) const;
  base::WeakPtr<BrowserService> AsWeakPtr() {
    return approval_weak_factory_.GetWeakPtr();
  }
  // The epoch of the lease whose page opened `contents`, or 0, read once.
  static uint64_t TakeOpener(content::WebContents* contents);
  // JAAL_OK while `epoch` is the live lease.
  jaal_status CheckLease(uint64_t epoch) const;
  // The same, even while something waits for the user's answer.
  jaal_status CheckPage(uint64_t epoch) const;
  // The navigation throttle stopped a frame from loading a non-web URL.
  void NoteBlockedNavigation(std::string_view scheme) {
    if (!actions_.empty()) {
      blocked_scheme_ = scheme;
    }
  }
  // When the agent last sent this page input; null before its first action.
  base::TimeTicks last_input() const { return last_input_; }
  // The request guard stopped guarding; the lease ends on the next task.
  void GuardFailed();

 private:
  friend class content::WebContentsUserData<BrowserService>;
  explicit BrowserService(content::WebContents* contents);
  WEB_CONTENTS_USER_DATA_KEY_DECL();

  struct Node {
    int backend_id = 0;
    base::DictValue json;
  };
  struct Tree {
    std::vector<std::string> order;
    std::map<std::string, std::string> refs_by_ax_id;
    std::map<std::string, Node, std::less<>> nodes;
  };
  struct Action {
    std::string type;
    std::string ref;
    std::string argument;
    double dx = 0;
    double dy = 0;
    // dialog: accept or dismiss.
    bool accept = false;
    // click: the pointer has moved onto the target and the hit test ran
    // again, since the move can reveal an overlay.
    bool moved = false;
    // fill: a value the vault's caller supplied, allowed in password fields.
    bool secret = false;
  };
  struct Command {
    std::string_view method;
    base::DictValue params;
  };
  struct PendingApproval {
    ApprovalDecision decision;
    // For an upload, which takes files instead of an approval.
    scoped_refptr<FileRequest> files;
    // The document that waits for the answer, when one does.
    bool of_document = false;
    content::WeakDocumentPtr document;
    base::OneShotTimer timeout;
  };
  using ProtocolReply = base::OnceCallback<void(base::DictValue)>;

  // content::WebContentsObserver:
  void DidStartNavigation(content::NavigationHandle* navigation) override;
  void DidOpenRequestedURL(content::WebContents* new_contents,
                           content::RenderFrameHost* source_render_frame_host,
                           const GURL& url,
                           const content::Referrer& referrer,
                           WindowOpenDisposition disposition,
                           ui::PageTransition transition,
                           bool started_from_context_menu,
                           bool renderer_initiated) override;
  void DidRedirectNavigation(content::NavigationHandle* navigation) override;
  void DidUpdateAudioMutingState(bool muted) override;
  void DidFinishNavigation(content::NavigationHandle* navigation) override;
  void PrimaryPageWillBeDeactivated(content::Page& page) override;
  void PrimaryPageChanged(content::Page& page) override;
  void DidGetUserInteraction(const blink::WebInputEvent& event) override;
  void PrimaryMainFrameRenderProcessGone(
      base::TerminationStatus status) override;
  void WebContentsDestroyed() override;
  void OnVisibilityChanged(content::Visibility visibility) override;
  void RenderFrameDeleted(content::RenderFrameHost* frame) override;

  // content::DevToolsAgentHostClient:
  bool MayAttachToURL(const GURL& url, bool is_webui) override;
  bool IsTrusted() override;
  bool MayReadLocalFiles() override;
  bool MayWriteLocalFiles() override;
  void AgentHostClosed(content::DevToolsAgentHost* host) override;
  void DispatchProtocolMessage(content::DevToolsAgentHost* host,
                               base::span<const uint8_t> message) override;

  bool Allows(const GURL& url) const;
  void ScrollToNode(int backend_id);
  void ReleaseSession();
  void EndLease(jaal_status status);
  void InvalidateRefs();
  void StartGuardedNavigation();
  // The URL browser_open_leased was given loaded no page, such as a download.
  bool OpenedNoPage() const;
  // Ends a lease on such a tab unless it still waits for the user.
  void EndUnopened();
  base::DictValue Describe(base::DictValue request);
  bool Hold(base::DictValue request, ApprovalDecision decision,
            scoped_refptr<FileRequest> files,
            content::WeakDocumentPtr document);
  // Denies the held requests whose document is gone, or every one, and tells
  // the app that nobody waits for them.
  void DropApprovals(bool all);
  // The agent acted here last, or so recently that a download it started can
  // still be on its way.
  bool ActedRecently() const;
  // Removes a held request. The caller answers it.
  std::unique_ptr<PendingApproval> Take(std::string_view id);
  void OnFilesChecked(uint64_t epoch, std::string id,
                      std::vector<base::FilePath> files, Reply reply,
                      bool found);
  void EmitAction(jaal_browser_action_phase phase, bool ok);
  void ReadChanges(bool baseline, Reply reply = {});
  void OnChanges(uint64_t epoch, uint64_t document, Reply reply,
                 base::Value fields);
  void EmitChanges();
  void ResetEditTracking();

  void Begin(Reply reply);
  void CopyHiddenFrame(uint64_t document, bool submitted);
  void FinishScreenshot(uint64_t document, std::string png);
  void Finish(jaal_status status, base::DictValue result = {});
  void FinishBatch(std::string_view stopped = {});
  void Send(std::string_view method,
            base::DictValue params,
            ProtocolReply reply);
  void ObservePage();
  void ReadTree();
  void OnTree(uint64_t document, base::DictValue result);
  Tree MakeTree(const base::ListValue& ax_nodes) const;
  base::DictValue Diff(const Tree& next) const;

  void NextAction();
  void ReadBox(int backend_id);
  void AtBox(int backend_id, base::DictValue result);
  void CheckHit(int backend_id, double x, double y, base::DictValue metrics);
  void CheckTextHit(int backend_id, double x, double y, base::DictValue result);
  void PrepareInput(int backend_id, double x, double y);
  void RunCommands();
  bool CheckAction();
  void QueueKey(std::string_view key, bool select_all = false);
  void FindOptions(const Node& node, std::vector<std::string>& options) const;
  bool ContainsNode(const Node& node, int backend_id) const;

  // browser_service_page.cc: dialogs and the requests an action starts.
  // True when `message` is a page event this service reads; it runs on the
  // next task.
  bool RoutePageEvent(std::string_view message);
  void OnPageEvent(const std::string& method, const base::DictValue& params);
  void EnableDomains();
  bool StopForDialog();
  // The page is going away. A navigation held for approval leaves it as it is.
  bool Navigating() const { return navigation_ && approvals_.empty(); }
  void HandleDialog();
  void DismissHiddenDialog();
  // Sends a command outside the one-command protocol queue: answering a
  // dialog that blocks the queue's pending input reply, or turning on dialog
  // reports before a page's first read.
  void SendAside(std::string_view method, base::DictValue params);
  void ForgetOldRequests();
  // A thread's lease follows its page to another site: same epoch, new
  // origin and request guard.
  void Rescope(const url::Origin& origin);
  // The lease is fine except that its new request guard is still attaching.
  bool GuardStarting(uint64_t epoch) const;
  void ReadMutations();
  void ReadSecretNames();
  // A text field's value also sits in its StaticText children.
  static void HideSecretText(Tree& tree);
  // The field holds part of the value FillSecret typed: a code's boxes each
  // take one digit of it.
  bool HoldsSecret(const base::DictValue& field) const;
  void OnSecretNames(uint64_t document, base::Value names);
  void OnMutations(uint64_t document, base::Value count);
  void StartQuietWait();
  bool AwaitingRequests() const;

  uint64_t epoch_ = 0;
  uint64_t document_ = 0;
  uint64_t tree_document_ = 0;
  int64_t navigation_ = 0;
  int64_t opening_navigation_ = 0;
  bool paused_ = false;
  // Start muted the tab, which EndLease undoes.
  bool muted_for_lease_ = false;
  bool setting_mute_ = false;
  bool ax_enabled_ = false;
  url::Origin origin_;
  LeaseEvent lease_event_;
  ApprovalEvent approval_event_;
  std::unique_ptr<BrowserRequestGuard> request_guard_;
  GURL initial_url_;
  base::RepeatingTimer initial_navigation_;
  base::TimeTicks initial_deadline_;
  base::OneShotTimer opened_download_;
  // The agent acted on this page last, not the user. It outlives the lease,
  // since a page can start a download long after.
  bool agent_drives_ = false;
  GURL user_url_;
  std::map<std::string, std::unique_ptr<PendingApproval>, std::less<>>
      approvals_;
  scoped_refptr<content::DevToolsAgentHost> host_;
  base::ScopedClosureRunner capturer_;
  Tree tree_;

  int command_id_ = 0;
  ProtocolReply protocol_reply_;
  Reply reply_;
  base::OneShotTimer timeout_;
  base::OneShotTimer settle_;
  std::vector<Action> actions_;
  size_t action_index_ = 0;
  uint64_t action_document_ = 0;
  std::deque<Command> commands_;
  base::ListValue diffs_;
  jaal_rect action_rect_{};
  bool action_dispatched_ = false;
  // Requests that start between the action's first input and just after its
  // last hold the settle (AwaitingRequests).
  base::TimeTicks action_started_;
  base::TimeTicks last_input_;
  // A dialog during a screenshot cancels it; a snapshot reports the dialog.
  bool capturing_ = false;
  std::string blocked_scheme_;
  // The action's DOM has stopped changing (ReadMutations), so its tree can
  // be read. The page's mutation count and when it last moved.
  bool quiet_ = false;
  // quiet_ holds for this document only; a navigation starts the wait over.
  uint64_t quiet_document_ = 0;
  std::optional<double> mutations_;
  base::TimeTicks mutations_moved_;
  // The quiet budget runs from the first read, after any navigation and
  // request waits, so a slow load can't use it up.
  base::TimeTicks quiet_started_;
  // The backend node to hit-test again once the pointer move is done.
  std::optional<int> recheck_;
  // By DevTools request ID. Kept in the browser process so the settle never
  // has to read the page.
  std::map<std::string, base::TimeTicks, std::less<>> requests_;
  // A main-frame navigation to another site is under way. A thread's lease
  // ends when it commits, and the running batch stops with "left_site".
  bool leaving_ = false;
  GURL leaving_for_;
  // {type, message, origin}. While it's open the page can't take input, so
  // every action but the answer stops.
  std::optional<base::DictValue> dialog_;
  // A click's mouse release a dialog cut off. It goes out once the dialog
  // is answered, so the page doesn't treat the next click as a drag.
  std::optional<base::DictValue> pending_release_;
  std::unique_ptr<JaalAgentOverlay> overlay_;
  bool overlay_enabled_ = false;
  base::RepeatingTimer edits_timer_;
  base::ListValue changed_fields_;
  base::ListValue previous_document_edits_;
  std::set<std::string, std::less<>> sensitive_edit_labels_;
  // Names of the page's inputs whose type or autocomplete marks a secret,
  // read before each tree read; the tree has no autocomplete.
  std::set<std::string, std::less<>> secret_names_;
  // DOM nodes FillSecret typed into. Refs change with each lease and pause,
  // so these hold until the page itself goes.
  std::set<int> secret_nodes_;
  std::string secret_value_;
  std::optional<uint64_t> secrets_document_;
  base::ListValue paused_navigations_;
  base::ListValue paused_submits_;
  uint32_t edit_count_ = 0;
  bool reading_edits_ = false;
  // The document_ of the read reading_edits_ waits on.
  uint64_t reading_document_ = 0;
  bool edits_changed_ = false;
  base::WeakPtrFactory<BrowserService> approval_weak_factory_{this};
  base::WeakPtrFactory<BrowserService> weak_factory_{this};
};

}  // namespace jaal

#endif  // JAAL_BROWSER_SERVICE_H_
