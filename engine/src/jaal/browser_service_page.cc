#include "jaal/browser_service.h"

#include <algorithm>
#include <array>
#include <memory>
#include <string>
#include <utility>
#include <vector>

#include "base/base64.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/task/bind_post_task.h"
#include "base/task/thread_pool.h"
#include "chrome/common/chrome_isolated_world_ids.h"
#include "components/tabs/public/tab_interface.h"
#include "components/viz/common/frame_sinks/copy_output_result.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/common/referrer.h"
#include "ui/base/page_transition_types.h"
#include "ui/base/window_open_disposition.h"
#include "mojo/public/cpp/bindings/callback_helpers.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/web_contents.h"
#include "base/strings/string_util.h"
#include "base/task/single_thread_task_runner.h"
#include "jaal/agent_files.h"
#include "jaal/browser_request_guard.h"
#include "jaal/browser_service_protocol.h"
#include "jaal/vault.h"
#include "ui/gfx/codec/png_codec.h"
#include "ui/gfx/geometry/size.h"
#include "url/gurl.h"
#include "url/origin.h"

namespace jaal {
using namespace browser_service_protocol;

namespace {

// Requests that start this soon after an action's first input belong to it,
// as docs/ai.md decides. Later ones (polling, analytics) don't hold the
// settle.
constexpr auto kRequestWindow = base::Milliseconds(150);
// The request types that carry an action's result. WebSockets, EventSource
// and media stay open and would always run the budget out.
constexpr auto kSettleTypes =
    std::to_array<std::string_view>({"Document", "XHR", "Fetch", "Script"});
// The longest an action waits for its requests, as docs/ai.md decides.
constexpr auto kRequestBudget = base::Seconds(2);
constexpr size_t kMaxRequests = 512;
// The names the tree may give each secret input, as kReadControls in
// browser_service_edits.cc lists them.
constexpr std::u16string_view kReadSecretNames = uR"JS((() => {
  const names = new Set();
  const text = (value) => (value || '').replace(/\s+/g, ' ').trim();
  for (const control of Array.from(document.querySelectorAll('input')).slice(0, 512)) {
    if (control.type !== 'password' && !/(?:^|\s)(?:one-time-code|current-password|new-password|cc-number|cc-csc)(?:$|\s)/i
        .test(control.getAttribute('autocomplete') || '')) continue;
    // innerText leaves out hidden text, as the accessible name does.
    const labels = Array.from(control.labels ?? [], (item) => item.innerText);
    // The sources Chrome builds an input's accessible name from; with none,
    // the tree names the field "", which then counts as secret.
    const found = [labels.join(' '), ...labels, control.ariaLabel, control.placeholder,
        control.title, (control.getAttribute('aria-labelledby') || '')
          .split(/\s+/).map((id) => document.getElementById(id)?.textContent || '').join(' ')]
      .map(text).filter(Boolean);
    for (const name of found.length ? found : ['']) names.add(name);
  }
  return Array.from(names).slice(0, 256);
})())JS";
// DOM quiet, as BrowserOS and chrome-devtools-mcp settle: the page counts as
// settled once its mutation count holds this long, polled this often, within
// a budget from the action's input. Requests and navigations wait apart.
constexpr auto kQuiet = base::Milliseconds(100);
constexpr auto kQuietPoll = base::Milliseconds(50);
constexpr auto kQuietBudget = base::Milliseconds(600);

// Counts DOM mutations from an observer in Chrome's internal isolated world,
// where the page can't see or replace it. Accessibility events would do, but
// Blink throttles them to one batch per 250 ms.
constexpr std::u16string_view kCountMutations = uR"JS((() => {
  const key = Symbol.for("jaal.mutations");
  let state = globalThis[key];
  if (!state) {
    state = globalThis[key] = {count: 0};
    new MutationObserver(records => { state.count += records.length; }).observe(
        document, {subtree: true, childList: true, attributes: true, characterData: true});
  }
  return state.count;
})())JS";
constexpr size_t kMaxDialogMessage = 500;
// The protocol queue matches replies to command_id_, so answers sent aside
// use an ID it never reaches and their replies are dropped.
constexpr int kAsideCommandId = 2'000'000'000;

// Page.enable and Network.enable send many events this service never reads
// (dataReceived, lifecycle). Parse only these.
constexpr auto kPageEvents = std::to_array<std::string_view>(
    {"\"method\":\"Page.javascriptDialogOpening\"",
     "\"method\":\"Page.javascriptDialogClosed\"",
     "\"method\":\"Network.requestWillBeSent\"",
     "\"method\":\"Network.loadingFinished\"",
     "\"method\":\"Network.loadingFailed\""});

}  // namespace

bool BrowserService::RoutePageEvent(std::string_view message) {
  if (std::ranges::none_of(kPageEvents, [message](std::string_view marker) {
        return message.find(marker) != std::string_view::npos;
      })) {
    return false;
  }
  auto event = base::JSONReader::ReadDict(message, base::JSON_PARSE_RFC);
  const std::string* method = event ? event->FindString("method") : nullptr;
  base::DictValue* params = event ? event->FindDict("params") : nullptr;
  if (!method || !params) {
    return false;
  }
  // Leave Chromium's DevTools dispatch stack first, as replies do.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE,
      base::BindOnce(
          [](base::WeakPtr<BrowserService> service, uint64_t epoch,
             std::string method, base::DictValue params) {
            if (service && service->epoch_ == epoch) {
              service->OnPageEvent(method, params);
            }
          },
          approval_weak_factory_.GetWeakPtr(), epoch_, *method,
          std::move(*params)));
  return true;
}

void BrowserService::OnPageEvent(const std::string& method,
                                 const base::DictValue& params) {
  if (method == "Page.javascriptDialogOpening" &&
      Text(params, "type") == "beforeunload") {
    // Leaving a page the agent is on is the agent's own choice, as in Codex
    // (allowBeforeUnload) and Playwright when nobody listens. During a
    // takeover the page can hold the user's work, so Chrome asks them.
    if (!paused_) {
      SendAside(kHandleDialog, base::DictValue().Set("accept", true));
    }
  } else if (method == "Page.javascriptDialogOpening") {
    std::string message(Text(params, "message"));
    std::string clipped;
    base::TruncateUTF8ToByteSize(message, kMaxDialogMessage, &clipped);
    const url::Origin from = url::Origin::Create(GURL(Text(params, "url")));
    dialog_ = base::DictValue()
                  .Set("type", Text(params, "type"))
                  .Set("message", std::move(clipped))
                  .Set("origin", from.opaque() ? "" : from.Serialize());
    // The page is blocked until the dialog closes, so a running batch or
    // snapshot would wait for its timeout.
    StopForDialog();
  } else if (method == "Page.javascriptDialogClosed") {
    dialog_.reset();
  } else if (method == "Network.requestWillBeSent") {
    if (requests_.size() < kMaxRequests &&
        std::ranges::find(kSettleTypes, Text(params, "type")) != kSettleTypes.end()) {
      requests_.emplace(std::string(Text(params, "requestId")),
                        base::TimeTicks::Now());
    }
  } else if (const auto found = requests_.find(Text(params, "requestId"));
             found != requests_.end()) {
    requests_.erase(found);
  }
}

bool BrowserService::StopForDialog() {
  if (!dialog_ || !reply_) {
    return false;
  }
  for (const auto& command : commands_) {
    if (command.method == kMouse && Text(command.params, "type") == "mouseReleased") {
      pending_release_ = command.params.Clone();
    }
  }
  if (capturing_) {
    Finish(JAAL_ERR_CANCELLED);
  } else if (actions_.empty()) {
    Finish(JAAL_OK, base::DictValue()
                        .Set("nodes", base::ListValue())
                        .Set("dialog", dialog_->Clone()));
  } else {
    FinishBatch("dialog");
  }
  return true;
}

void BrowserService::HandleDialog() {
  if (CheckLease(epoch_) != JAAL_OK) {
    FinishBatch("lease_unavailable");
    return;
  }
  if (!dialog_) {
    FinishBatch("no_dialog");
    return;
  }
  const auto& action = actions_[action_index_];
  auto params = base::DictValue().Set("accept", action.accept);
  if (!action.argument.empty()) {
    params.Set("promptText", action.argument);
  }
  action_rect_ = {};
  EmitAction(JAAL_BROWSER_ACTION_DISPATCHED, false);
  action_started_ = base::TimeTicks::Now();
  StartQuietWait();
  Send(kHandleDialog, std::move(params),
       base::BindOnce(
           [](BrowserService* service, base::DictValue result) {
             if (result.Find("error")) {
               // Chrome has no dialog to answer, so none is open.
               service->dialog_.reset();
               service->FinishBatch("dialog_failed");
               return;
             }
             service->dialog_.reset();
             if (auto release = std::exchange(service->pending_release_, std::nullopt)) {
               service->Send(kMouse, std::move(*release),
                             base::BindOnce([](BrowserService* service,
                                               base::DictValue) { service->ObservePage(); },
                                            base::Unretained(service)));
               return;
             }
             service->ObservePage();
           },
           base::Unretained(this)));
}

void BrowserService::DismissHiddenDialog() {
  // A leased tab has a debugger attached, so Chrome shows its dialogs instead
  // of suppressing them as it does in background tabs. Nobody sees a dialog
  // on a hidden agent tab, and it would freeze the page after the lease.
  if (!dialog_ || !host_ ||
      web_contents()->GetVisibility() == content::Visibility::VISIBLE) {
    return;
  }
  SendAside(kHandleDialog, base::DictValue().Set("accept", false));
}

void BrowserService::SendAside(std::string_view method, base::DictValue params) {
  if (!host_) {
    return;
  }
  const auto message = base::DictValue()
                           .Set("id", kAsideCommandId)
                           .Set("method", method)
                           .Set("params", std::move(params));
  std::string bytes;
  if (base::JSONWriter::Write(message, &bytes)) {
    auto host = host_;
    host->DispatchProtocolMessage(this, base::as_byte_span(bytes));
  }
}

void BrowserService::StartQuietWait() {
  quiet_ = false;
  mutations_.reset();
  mutations_moved_ = base::TimeTicks::Now();
  quiet_started_ = base::TimeTicks();
}

void BrowserService::ReadMutations() {
  if (quiet_ && quiet_document_ != document_) {
    StartQuietWait();
  }
  if (quiet_started_.is_null()) {
    quiet_started_ = base::TimeTicks::Now();
  }
  auto* frame = web_contents()->GetPrimaryMainFrame();
  if (!frame->IsRenderFrameLive()) {
    quiet_ = true;
    quiet_document_ = document_;
    ReadTree();
    return;
  }
  // weak_factory_ drops the answer once the batch finishes (Finish); a
  // renderer that goes away answers with no value.
  frame->ExecuteJavaScriptInIsolatedWorld(
      std::u16string(kCountMutations),
      mojo::WrapCallbackWithDefaultInvokeIfNotRun(
          base::BindPostTaskToCurrentDefault(
              base::BindOnce(&BrowserService::OnMutations,
                             weak_factory_.GetWeakPtr(), document_)),
          base::Value()),
      ISOLATED_WORLD_ID_CHROME_INTERNAL);
}

void BrowserService::ReadSecretNames() {
  auto* frame = web_contents()->GetPrimaryMainFrame();
  if (!frame->IsRenderFrameLive()) {
    OnSecretNames(document_, base::Value());
    return;
  }
  frame->ExecuteJavaScriptInIsolatedWorld(
      std::u16string(kReadSecretNames),
      mojo::WrapCallbackWithDefaultInvokeIfNotRun(
          base::BindPostTaskToCurrentDefault(
              base::BindOnce(&BrowserService::OnSecretNames,
                             weak_factory_.GetWeakPtr(), document_)),
          base::Value()),
      ISOLATED_WORLD_ID_CHROME_INTERNAL);
}

// A page that didn't answer keeps the names it gave last, so a busy
// renderer can't unmask a field it named before.
void BrowserService::OnSecretNames(uint64_t document, base::Value names) {
  if (document != document_) {
    ReadTree();
    return;
  }
  if (const auto* list = names.GetIfList()) {
    secret_names_.clear();
    for (const auto& name : *list) {
      if (const auto* text = name.GetIfString()) {
        secret_names_.insert(*text);
      }
    }
  }
  secrets_document_ = document;
  ReadTree();
}

bool BrowserService::HoldsSecret(const base::DictValue& field) const {
  // Longer than any code, the value sits whole in the field it was typed in.
  constexpr size_t kMaxCode = 12;
  const auto value = Text(field, "value");
  return !value.empty() && !secret_value_.empty() &&
         (value == secret_value_ || (secret_value_.size() <= kMaxCode &&
                                     secret_value_.contains(value)));
}

void BrowserService::HideSecretText(Tree& tree) {
  std::vector<std::string> secret;
  for (const auto& [ref, node] : tree.nodes) {
    if (node.json.FindBool("secret").value_or(false)) {
      secret.push_back(ref);
    }
  }
  while (!secret.empty()) {
    const std::string ref = std::move(secret.back());
    secret.pop_back();
    const auto* children = tree.nodes.at(ref).json.FindList("children");
    if (!children) {
      continue;
    }
    for (const auto& child : *children) {
      const auto* child_ref = child.GetIfString();
      const auto found = child_ref ? tree.nodes.find(*child_ref) : tree.nodes.end();
      if (found == tree.nodes.end()) {
        continue;
      }
      // A <select> named "2FA method" keeps its choices, which are the
      // page's, but not which one is picked.
      if (Text(found->second.json, "role") == "option") {
        found->second.json.Remove("selected");
      } else {
        found->second.json.Remove("name");
        found->second.json.Remove("value");
        secret.push_back(found->first);
      }
    }
  }
}

void BrowserService::GuardFailed() {
  // The guard can fail inside DevTools' detach loop, which must not see the
  // guard destroyed.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE,
      base::BindOnce(
          [](base::WeakPtr<BrowserService> service, uint64_t epoch) {
            if (service && epoch && service->epoch_ == epoch &&
                service->request_guard_ && service->request_guard_->Failed()) {
              service->EndLease(JAAL_ERR_DENIED);
            }
          },
          approval_weak_factory_.GetWeakPtr(), epoch_));
}

void BrowserService::DidUpdateAudioMutingState(bool muted) {
  // The user muted or unmuted the tab; EndLease leaves it as they set it.
  if (!setting_mute_) {
    muted_for_lease_ = false;
  }
}

void BrowserService::OnMutations(uint64_t document, base::Value count) {
  if (actions_.empty()) {
    return;
  }
  const auto now = base::TimeTicks::Now();
  const std::optional<double> read = count.GetIfDouble();
  if (document != document_ || !read) {
    // A new document or no answer: the next read starts over.
    StartQuietWait();
  } else if (read != mutations_) {
    mutations_ = read;
    mutations_moved_ = now;
  }
  if (quiet_started_.is_null()) {
    quiet_started_ = now;
  }
  if ((read && now - mutations_moved_ >= kQuiet) ||
      now - quiet_started_ >= kQuietBudget) {
    quiet_ = true;
    quiet_document_ = document_;
    ReadTree();
    return;
  }
  settle_.Start(FROM_HERE, kQuietPoll,
                base::BindOnce(&BrowserService::ReadTree, base::Unretained(this)));
}

void BrowserService::Rescope(const url::Origin& origin) {
  // The rest of the batch named refs on the old page.
  if (!actions_.empty()) {
    FinishBatch("site_changed");
  }
  DropApprovals(/*all=*/true);
  if (!epoch_) {
    return;
  }
  leaving_ = false;
  leaving_for_ = GURL();
  origin_ = origin;
  // The guard's session on the page stays attached. A new one would leave the
  // requests the page sends while it loads to loader factories nobody guards.
  // Until the site's workers are guarded too, CheckLease refuses actions and
  // reads wait (GuardStarting).
  request_guard_->MoveTo(origin_);
  if (request_guard_->Failed()) {
    // Nothing can hold this page's writes, so the agent can't stay on it.
    EndLease(JAAL_ERR_DENIED);
  }
}

bool BrowserService::GuardStarting(uint64_t epoch) const {
  return epoch_ && epoch == epoch_ && host_ && !paused_ &&
         approvals_.empty() && request_guard_ && !request_guard_->Ready() &&
         !request_guard_->Failed() &&
         web_contents()->GetPrimaryMainFrame()->GetLastCommittedOrigin() ==
             origin_;
}

bool BrowserService::AwaitingRequests() const {
  if (actions_.empty() || action_started_.is_null() ||
      base::TimeTicks::Now() - action_started_ >= kRequestBudget) {
    return false;
  }
  return std::ranges::any_of(requests_, [this](const auto& request) {
    return request.second >= action_started_ &&
           request.second - last_input_ <= kRequestWindow;
  });
}

void BrowserService::ForgetOldRequests() {
  // Long polls and requests that outlived a pause never report finishing.
  const auto oldest = base::TimeTicks::Now() - kRequestBudget;
  std::erase_if(requests_, [oldest](const auto& request) {
    return request.second < oldest;
  });
}

void BrowserService::EnableDomains() {
  // Page reports dialogs and Network reports the requests an action starts.
  // Without them the service still works: it can't see dialogs or wait for
  // requests, so only the accessibility domain is required.
  Send(kEnableAX, {},
       base::BindOnce(
           [](BrowserService* service, base::DictValue result) {
             if (result.Find("error")) {
               service->Finish(JAAL_ERR_INTERNAL);
               return;
             }
             service->Send(
                 kEnablePage, {},
                 base::BindOnce(
                     [](BrowserService* service, base::DictValue) {
                       service->Send(
                           kEnableNetwork,
                           base::DictValue()
                               .Set("maxTotalBufferSize", 0)
                               .Set("maxResourceBufferSize", 0),
                           base::BindOnce(
                               [](BrowserService* service, base::DictValue) {
                                 service->ax_enabled_ = true;
                                 service->ReadTree();
                               },
                               base::Unretained(service)));
                     },
                     base::Unretained(service)));
           },
           base::Unretained(this)));
}

jaal_status BrowserService::Screenshot(uint64_t epoch, Reply reply) {
  // The approval card can show the page its request came from.
  if (jaal_status status = CheckPage(epoch); status != JAAL_OK) {
    return status;
  }
  // The vault's fill is on the page; the UI refuses too (vault/seal.rs).
  if (VaultTab::IsSealed(web_contents())) {
    return JAAL_ERR_DENIED;
  }
  // A pending approval must not wait for a background picture. A file
  // chooser or held form can stop frame presentation even in a visible tab.
  const bool hidden =
      web_contents()->GetVisibility() != content::Visibility::VISIBLE;
  if (reply_ || navigation_ || dialog_ || (hidden && !approvals_.empty()) ||
      std::ranges::any_of(approvals_, [](const auto& entry) {
        return entry.second->files != nullptr;
      })) {
    return JAAL_ERR_DENIED;
  }
  // Unlike a stalled input command, a late picture can be discarded without
  // detaching the session. Bound the wait for frame submission as well as copy.
  reply_ = std::move(reply);
  capturing_ = true;
  timeout_.Start(FROM_HERE, base::Seconds(3),
                 base::BindOnce(&BrowserService::Finish, base::Unretained(this),
                                JAAL_ERR_CANCELLED, base::DictValue()));
  if (hidden) {
    // The lease keeps the page painting. Wait for a submitted frame, not
    // the on-screen presentation Page.captureScreenshot waits for.
    web_contents()->GetPrimaryMainFrame()->InsertVisualStateCallback(
        base::BindOnce(&BrowserService::CopyHiddenFrame,
                       weak_factory_.GetWeakPtr(), document_));
    return JAAL_OK;
  }
  Send(kScreenshot,
       base::DictValue()
           .Set("format", "png")
           .Set("captureBeyondViewport", false),
       base::BindOnce(
           [](BrowserService* service, uint64_t document,
              base::DictValue result) {
             auto* data = result.FindString("data");
             service->FinishScreenshot(document, data ? std::move(*data) : "");
           },
           base::Unretained(this), document_));
  return JAAL_OK;
}

void BrowserService::CopyHiddenFrame(uint64_t document, bool submitted) {
  auto* view = web_contents()->GetPrimaryMainFrame()->GetView();
  if (!submitted || document != document_ || navigation_ ||
      CheckLease(epoch_) != JAAL_OK || VaultTab::IsSealed(web_contents()) ||
      !view || !view->IsSurfaceAvailableForCopy()) {
    Finish(JAAL_ERR_CANCELLED);
    return;
  }
  auto size = view->GetViewBounds().size();
  const int edge = std::max(size.width(), size.height());
  if (edge > 1024) {
    size = gfx::ScaleToRoundedSize(size, 1024.f / edge);
  }
  if (size.IsEmpty()) {
    Finish(JAAL_ERR_CANCELLED);
    return;
  }
  auto copied = base::BindOnce(
      [](base::WeakPtr<BrowserService> service, uint64_t document,
         const content::CopyFromSurfaceResult& result) {
        if (!service) {
          return;
        }
        if (!result.has_value() || result->bitmap.drawsNothing()) {
          service->Finish(JAAL_ERR_CANCELLED);
          return;
        }
        base::ThreadPool::PostTaskAndReplyWithResult(
            FROM_HERE, {base::TaskPriority::USER_VISIBLE},
            base::BindOnce(
                [](const SkBitmap& bitmap) {
                  auto png =
                      gfx::PNGCodec::FastEncodeBGRASkBitmap(bitmap, false);
                  return png ? base::Base64Encode(*png) : std::string();
                },
                result->bitmap),
            base::BindOnce(&BrowserService::FinishScreenshot, service,
                           document));
      },
      weak_factory_.GetWeakPtr(), document);
  view->CopyFromSurface(gfx::Rect(), size, base::Seconds(1),
                        base::BindPostTaskToCurrentDefault(std::move(copied)));
}

void BrowserService::FinishScreenshot(uint64_t document, std::string png) {
  if (document_ != document || navigation_ || CheckPage(epoch_) != JAAL_OK ||
      VaultTab::IsSealed(web_contents())) {
    Finish(JAAL_ERR_CANCELLED);
    return;
  }
  if (png.empty() || png.size() > 4 * 1024 * 1024) {
    Finish(JAAL_ERR_INTERNAL);
    return;
  }
  Finish(JAAL_OK, base::DictValue().Set("png", std::move(png)));
}

bool BrowserService::MayAttachToURL(const GURL& url, bool is_webui) {
  return AgentMayAttachToURL(url, is_webui);
}

bool BrowserService::IsTrusted() {
  return false;
}
bool BrowserService::MayReadLocalFiles() {
  return false;
}
bool BrowserService::MayWriteLocalFiles() {
  return false;
}

// Chromium calls this on the source tab for a link with a target and for
// window.open before the new tab joins a strip, and engine.cc reads the mark
// on the tab-inserted event. A tab Chrome opens itself, such as on a middle
// click, is already in a strip here; marking it would surface on a later
// move between windows.
void BrowserService::DidOpenRequestedURL(content::WebContents* new_contents,
                                         content::RenderFrameHost*,
                                         const GURL&,
                                         const content::Referrer&,
                                         WindowOpenDisposition,
                                         ui::PageTransition,
                                         bool,
                                         bool) {
  if (!new_contents || AgentPopup::FromWebContents(new_contents)) {
    return;
  }
  const bool marks =
      epoch_ && !paused_ && !tabs::TabInterface::MaybeGetFromContents(new_contents);
  if (marks || agent_drives_) {
    AgentPopup::CreateForWebContents(new_contents, AsWeakPtr(),
                                     marks ? epoch_ : uint64_t{0},
                                     agent_drives_);
  }
}

uint64_t BrowserService::TakeOpener(content::WebContents* contents) {
  auto* popup = AgentPopup::FromWebContents(contents);
  return popup ? popup->TakeEpoch() : 0;
}

}  // namespace jaal
