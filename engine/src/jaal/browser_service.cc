#include "jaal/browser_service.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <optional>
#include <utility>

#include "base/auto_reset.h"
#include "base/check.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_util.h"
#include "base/strings/string_view_util.h"
#include "base/task/single_thread_task_runner.h"
#include "base/uuid.h"
#include "build/build_config.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/browser_context.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "jaal/browser_request_guard.h"
#include "jaal/browser_service_protocol.h"
#include "jaal/agent_overlay.h"
#include "jaal/vault.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/size.h"

namespace jaal {
using namespace browser_service_protocol;

namespace {

base::DictValue RectJson(jaal_rect rect) {
  return base::DictValue().Set("x", rect.x).Set("y", rect.y)
      .Set("width", rect.width).Set("height", rect.height);
}

constexpr auto kSettle = base::Milliseconds(120);
constexpr auto kRequestTimeout = base::Seconds(15);

bool LeasableUrl(const GURL& url) {
  constexpr std::array<std::string_view, 0> kNeverForAgents = {};
  return url.SchemeIsHTTPOrHTTPS() &&
         !url.DomainIs("chromewebstore.google.com") &&
         !url.DomainIs("chrome.google.com") && url.host() != "jaal" &&
         std::ranges::find(kNeverForAgents, url.host()) == kNeverForAgents.end();
}

// A ref from another tab or a past lease cannot name a new node, even if
// the caller accidentally pairs it with the current epoch.
std::string NewRef() {
  static uint64_t next = 0;
  return "e" + base::NumberToString(++next);
}

}  // namespace

WEB_CONTENTS_USER_DATA_KEY_IMPL(BrowserService);

BrowserService::BrowserService(content::WebContents* contents)
    : content::WebContentsUserData<BrowserService>(*contents),
      content::WebContentsObserver(contents) {}

BrowserService::~BrowserService() {
  EndLease(JAAL_ERR_GONE);
}

jaal_status BrowserService::Start(uint64_t epoch,
                                  LeaseEvent event,
                                  ApprovalEvent approval_event,
                                  const GURL* initial_url) {
  if (epoch_) {
    return JAAL_ERR_DENIED;
  }
  content::RenderFrameHost* frame = web_contents()->GetPrimaryMainFrame();
  const bool opening = initial_url && approval_event &&
                       LeasableUrl(*initial_url) &&
                       (frame->GetLastCommittedURL().IsAboutBlank() ||
                        frame->GetLastCommittedURL().is_empty());
  if (web_contents()->GetBrowserContext()->IsOffTheRecord() ||
      (!opening && (!LeasableUrl(frame->GetLastCommittedURL()) ||
                    frame->GetLastCommittedOrigin().opaque()))) {
    return JAAL_ERR_DENIED;
  }
  if ((!opening && !frame->IsRenderFrameLive()) || frame->IsErrorDocument()) {
    return JAAL_ERR_GONE;
  }
  if (!opening && web_contents()->IsLoading()) {
    return JAAL_ERR_CANCELLED;
  }
  origin_ = opening ? url::Origin::Create(*initial_url)
                    : frame->GetLastCommittedOrigin();
  if (opening) {
    initial_url_ = *initial_url;
  }
  host_ = content::DevToolsAgentHost::GetOrCreateFor(web_contents());
  if (!host_->AttachClient(this)) {
    host_.reset();
    initial_url_ = GURL();
    return JAAL_ERR_DENIED;
  }
  // A page that alerts while it loads blocks the renderer before the first
  // read could turn this on.
  SendAside(kEnablePage, {});
  // A leased tab is usually in the background: it acts focused, so menus
  // don't close on blur, and stays silent unless it was already playing.
  SendAside(kFocusEmulation, base::DictValue().Set("enabled", true));
  muted_for_lease_ = !web_contents()->IsAudioMuted() &&
                     !web_contents()->IsCurrentlyAudible();
  if (muted_for_lease_) {
    base::AutoReset<bool> setting(&setting_mute_, true);
    web_contents()->SetAudioMuted(true);
  }
  epoch_ = epoch;
  lease_event_ = std::move(event);
  approval_event_ = std::move(approval_event);
  capturer_ = web_contents()->IncrementCapturerCount(
      web_contents()->GetViewBounds().size(), /*stay_hidden=*/true, /*stay_awake=*/true,
      /*is_activity=*/false);
  if (approval_event_) {
    request_guard_ = std::make_unique<BrowserRequestGuard>(
        *this, *web_contents(), origin_);
    request_guard_->Start();
  }
  if (opening) {
    initial_deadline_ = base::TimeTicks::Now() + base::Seconds(5);
    initial_navigation_.Start(FROM_HERE, base::Milliseconds(20), this,
                             &BrowserService::StartGuardedNavigation);
  }
  return JAAL_OK;
}

void BrowserService::StartGuardedNavigation() {
  if (paused_ || base::TimeTicks::Now() >= initial_deadline_) {
    EndLease(JAAL_ERR_DENIED);
    return;
  }
  if (!request_guard_->Ready()) {
    return;
  }
  initial_navigation_.Stop();
  content::NavigationController::LoadURLParams params(initial_url_);
  web_contents()->GetController().LoadURLWithParams(params);
}

bool BrowserService::RequiresApproval() const {
  return epoch_ && !paused_ && approval_event_;
}

bool BrowserService::HoldApproval(base::DictValue request,
                                  ApprovalDecision decision) {
  if (!epoch_ || !approval_event_ || approvals_.size() >= 32 ||
      !request_guard_ || !request_guard_->Ready()) {
    return false;
  }
  std::string id = base::Uuid::GenerateRandomV4().AsLowercaseString();
  request.Set("id", id);
  const bool click = action_dispatched_ &&
      actions_[action_index_].type == "click";
  request.Set("submitter_rect", RectJson(click ? action_rect_ : jaal_rect{}));
  if (overlay_ && click) {
    overlay_->Target(action_rect_, false, true);
  }
  if (action_index_ < actions_.size() && actions_[action_index_].type == "click") {
    const auto target = tree_.nodes.find(actions_[action_index_].ref);
    if (target != tree_.nodes.end() && Text(target->second.json, "role") == "button") {
      request.Set("button", Text(target->second.json, "name"));
    }
  }
  std::string payload;
  if (!base::JSONWriter::Write(request, &payload)) {
    return false;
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
            std::move(decision).Run(approve && service && service->epoch_ == epoch);
          },
          approval_weak_factory_.GetWeakPtr(), epoch, approve, std::move(decision)));
  return JAAL_OK;
}

jaal_status BrowserService::End(uint64_t epoch) {
  if (!epoch_ || epoch != epoch_) {
    return JAAL_ERR_GONE;
  }
  EndLease(JAAL_ERR_CANCELLED);
  return JAAL_OK;
}

jaal_status BrowserService::CheckLease(uint64_t epoch) const {
  if (!epoch_ || epoch != epoch_) {
    return JAAL_ERR_GONE;
  }
  // AgentHostClosed drops host_ and ends the lease on the next task.
  if (!host_ && !paused_) {
    return JAAL_ERR_GONE;
  }
  if (paused_ || !host_ ||
      web_contents()->GetPrimaryMainFrame()->GetLastCommittedOrigin() !=
          origin_) {
    return JAAL_ERR_DENIED;
  }
  if (!approvals_.empty() || (request_guard_ && !request_guard_->Ready())) {
    return JAAL_ERR_DENIED;
  }
  return JAAL_OK;
}

jaal_status BrowserService::Snapshot(uint64_t epoch, Reply reply) {
  // After a site change the first read waits for the new guard (ReadTree).
  if (jaal_status status = CheckLease(epoch);
      status != JAAL_OK && !GuardStarting(epoch)) {
    return status;
  }
  if (reply_) {
    return JAAL_ERR_DENIED;
  }
  Begin(std::move(reply));
  ObservePage();
  return JAAL_OK;
}

jaal_status BrowserService::Act(uint64_t epoch,
                                std::string_view request,
                                Reply reply) {
  if (jaal_status status = CheckLease(epoch); status != JAAL_OK) {
    return status;
  }
  if (reply_) {
    return JAAL_ERR_DENIED;
  }
  if (request.size() > 64 * 1024) {
    return JAAL_ERR_INVALID;
  }
  auto json = base::JSONReader::Read(request, base::JSON_PARSE_RFC);
  // The act boundary never grants raw access to the internal command queue.
  if (json && json->is_dict() && json->GetDict().Find("method")) {
    return JAAL_ERR_DENIED;
  }
  if (!json || !json->is_list() || json->GetList().empty() ||
      json->GetList().size() > 32) {
    return JAAL_ERR_INVALID;
  }
  std::vector<Action> actions;
  for (const auto& item : json->GetList()) {
    const auto* dict = item.GetIfDict();
    if (!dict) {
      return JAAL_ERR_INVALID;
    }
    if (dict->Find("method")) {
      return JAAL_ERR_DENIED;
    }
    Action action{.type = std::string(Text(*dict, "type")),
                  .ref = std::string(Text(*dict, "ref"))};
    if (action.type == "dialog") {
      const std::string* text = dict->FindString("text");
      if (!action.ref.empty() || (text && text->size() > 2000)) {
        return JAAL_ERR_INVALID;
      }
      action.accept = dict->FindBool("accept").value_or(false);
      action.argument = text ? *text : std::string();
    } else if (action.ref.empty()) {
      return JAAL_ERR_INVALID;
    } else if (action.type == "fill" || action.type == "press" ||
        action.type == "select") {
      const char* field = action.type == "fill"    ? "text"
                          : action.type == "press" ? "key"
                                                   : "label";
      const std::string* argument = dict->FindString(field);
      if (!argument || (action.type == "press" && !LookupKey(*argument))) {
        return JAAL_ERR_INVALID;
      }
      action.argument = *argument;
    } else if (action.type == "scroll") {
      action.dx = dict->FindDouble("delta_x").value_or(0);
      action.dy = dict->FindDouble("delta_y").value_or(0);
      if (std::abs(action.dx) > 10000 || std::abs(action.dy) > 10000 ||
          (!action.dx && !action.dy)) {
        return JAAL_ERR_INVALID;
      }
    } else if (action.type != "click" && action.type != "hover") {
      return JAAL_ERR_INVALID;
    }
    actions.push_back(std::move(action));
  }
  actions_ = std::move(actions);
  Begin(std::move(reply));
  NextAction();
  return JAAL_OK;
}

void BrowserService::Begin(Reply reply) {
  reply_ = std::move(reply);
  timeout_.Start(FROM_HERE, kRequestTimeout,
                 base::BindOnce(
                     [](BrowserService* service) {
                       if (!service->actions_.empty()) {
                         service->FinishBatch("timed_out");
                       }
                       // Detach to cancel a stalled input command before a new
                       // lease can run.
                       service->EndLease(JAAL_ERR_CANCELLED);
                     },
                     base::Unretained(this)));
}

void BrowserService::Finish(jaal_status status, base::DictValue result) {
  weak_factory_.InvalidateWeakPtrs();
  timeout_.Stop();
  settle_.Stop();
  protocol_reply_.Reset();
  secrets_document_.reset();
  blocked_scheme_.clear();
  actions_.clear();
  commands_.clear();
  action_index_ = 0;
  action_dispatched_ = false;
  action_started_ = base::TimeTicks();
  capturing_ = false;
  quiet_ = false;
  recheck_.reset();
  diffs_ = base::ListValue();
  if (reply_) {
    std::string json;
    if (status == JAAL_OK && !base::JSONWriter::Write(result, &json)) {
      status = JAAL_ERR_INTERNAL;
    }
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(std::move(reply_), status, std::move(json)));
  }
}

void BrowserService::FinishBatch(std::string_view stopped) {
  if (action_dispatched_) {
    EmitAction(JAAL_BROWSER_ACTION_SETTLED, false);
  }
  auto result = base::DictValue().Set("diffs", std::move(diffs_));
  if (!stopped.empty()) {
    result.Set("stopped", stopped);
  }
  if (dialog_) {
    result.Set("dialog", dialog_->Clone());
  }
  if (!blocked_scheme_.empty()) {
    result.Set("navigation_blocked", std::exchange(blocked_scheme_, {}));
  }
  // Each finished action's diff was read once its DOM went quiet, so the
  // caller needn't sample the page again.
  result.Set("settle", "dom");
  Finish(JAAL_OK, std::move(result));
}

bool BrowserService::Allows(const GURL& url) const {
  return LeasableUrl(url) && url::Origin::Create(url) == origin_;
}

void BrowserService::ReleaseSession() {
  if (auto host = std::move(host_)) {
    host->DetachClient(this);
  }
  capturer_.RunAndReset();
  ax_enabled_ = false;
  // Detached, the service hears neither the dialog closing nor the
  // requests finishing.
  dialog_.reset();
  pending_release_.reset();
  requests_.clear();
}

void BrowserService::EndLease(jaal_status status) {
  if (!epoch_) {
    return;
  }
  const uint64_t epoch = epoch_;
  // DENIED: PrimaryPageChanged saw the page commit on another site.
  if (leaving_ && status == JAAL_ERR_DENIED && !actions_.empty()) {
    FinishBatch("left_site");
  }
  leaving_ = false;
  // GONE means the tab or its renderer is going away, dialog and all.
  if (status != JAAL_ERR_GONE) {
    DismissHiddenDialog();
  }
  while (!approvals_.empty()) {
    ResolveApproval(epoch, approvals_.begin()->first, false);
  }
  if (paused_) {
    ResetEditTracking();
  }
  epoch_ = 0;
  if (std::exchange(muted_for_lease_, false)) {
    base::AutoReset<bool> setting(&setting_mute_, true);
    web_contents()->SetAudioMuted(false);
  }
  overlay_.reset();
  changed_fields_.clear();
  previous_document_edits_.clear();
  sensitive_edit_labels_.clear();
  paused_navigations_.clear();
  paused_submits_.clear();
  dialog_.reset();
  pending_release_.reset();
  requests_.clear();
  auto event = std::move(lease_event_);
  approval_event_.Reset();
  initial_navigation_.Stop();
  initial_url_ = GURL();
  request_guard_.reset();
  Finish(status);
  ReleaseSession();
  paused_ = false;
  navigation_ = 0;
  opening_navigation_ = 0;
  InvalidateRefs();
  tree_ = Tree();
  event.Run({.kind = JAAL_EVENT_BROWSER_LEASE_ENDED, .lease_epoch = epoch});
}

void BrowserService::AgentHostClosed(content::DevToolsAgentHost* host) {
  if (host == host_.get()) {
    host_.reset();
    // A commit to another site force-detaches every session in one loop over
    // raw pointers, and the request guard's session can be next. Ending the
    // lease here would free it mid-loop, so end it on the next task. Until
    // then CheckLease denies every call because host_ is gone.
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(
                       [](base::WeakPtr<BrowserService> service, uint64_t epoch) {
                         if (service && service->epoch_ == epoch) {
                           service->EndLease(JAAL_ERR_GONE);
                         }
                       },
                       approval_weak_factory_.GetWeakPtr(), epoch_));
  }
}

void BrowserService::DidStartNavigation(content::NavigationHandle* navigation) {
  if (!epoch_ || !navigation->IsInPrimaryMainFrame() ||
      navigation->IsSameDocument()) {
    return;
  }
  navigation_ = navigation->GetNavigationId();
  if (!paused_ && initial_url_.is_valid() &&
      navigation->GetURL() == initial_url_ && !opening_navigation_) {
    opening_navigation_ = navigation_;
    lease_event_.Run({.kind = JAAL_EVENT_BROWSER_ACTION, .lease_epoch = epoch_,
                      .action_kind = JAAL_BROWSER_ACTION_NAVIGATE,
                      .action_phase = JAAL_BROWSER_ACTION_DISPATCHED});
  }
  InvalidateRefs();
  DidRedirectNavigation(navigation);
}

void BrowserService::DidRedirectNavigation(
    content::NavigationHandle* navigation) {
  if (!epoch_ || !navigation->IsInPrimaryMainFrame()) {
    return;
  }
  leaving_ = !Allows(navigation->GetURL());
  if (!leaving_ || approval_event_) {
    return;
  }
  if (!actions_.empty()) {
    FinishBatch("navigation_outside_grant");
  }
  EndLease(JAAL_ERR_DENIED);
}

void BrowserService::PrimaryPageChanged(content::Page& page) {
  if (epoch_) {
    InvalidateRefs();
    reading_edits_ = false;
    dialog_.reset();
    pending_release_.reset();
    if (overlay_) {
      overlay_->Target({}, false, false);
    }
    const auto& current = web_contents()->GetPrimaryMainFrame()->GetLastCommittedURL();
    if (initial_url_.is_valid() && current.IsAboutBlank()) {
      return;
    }
    initial_url_ = GURL();
    // An error page or a sandboxed document commits with an opaque origin,
    // which no guard can hold.
    auto* frame = web_contents()->GetPrimaryMainFrame();
    if (!Allows(current) && approval_event_ && !paused_ &&
        LeasableUrl(current) && !frame->IsErrorDocument() &&
        !frame->GetLastCommittedOrigin().opaque()) {
      Rescope(frame->GetLastCommittedOrigin());
    } else if (!Allows(current) || frame->IsErrorDocument() ||
               frame->GetLastCommittedOrigin().opaque()) {
      // CheckLease compares the committed origin, which an error page or a
      // sandboxed document never matches.
      EndLease(JAAL_ERR_DENIED);
    } else if (paused_) {
      for (auto& field : changed_fields_) {
        if (previous_document_edits_.size() < 512) {
          previous_document_edits_.Append(std::move(field));
        }
      }
      changed_fields_.clear();
      ReadChanges(true);
    }
  }
}

void BrowserService::InvalidateRefs() {
  ++document_;
}

void BrowserService::PrimaryMainFrameRenderProcessGone(
    base::TerminationStatus status) {
  EndLease(JAAL_ERR_GONE);
}

void BrowserService::WebContentsDestroyed() {
  muted_for_lease_ = false;
  EndLease(JAAL_ERR_GONE);
}

void BrowserService::Send(std::string_view method,
                          base::DictValue params,
                          ProtocolReply reply) {
  // All paths to the page session pass through this gate, including calls
  // made by the action state machine after an asynchronous response.
  if (std::ranges::find(kMethods, method) == kMethods.end() ||
      CheckLease(epoch_) != JAAL_OK) {
    Finish(JAAL_ERR_DENIED);
    return;
  }
  CHECK(!protocol_reply_);
  const auto message = base::DictValue()
                           .Set("id", ++command_id_)
                           .Set("method", method)
                           .Set("params", std::move(params));
  std::string bytes;
  if (!base::JSONWriter::Write(message, &bytes)) {
    Finish(JAAL_ERR_INTERNAL);
    return;
  }
  protocol_reply_ = std::move(reply);
  auto host = host_;  // An in-process response can arrive during dispatch.
  host->DispatchProtocolMessage(this, base::as_byte_span(bytes));
}

void BrowserService::DispatchProtocolMessage(
    content::DevToolsAgentHost* host,
    base::span<const uint8_t> message) {
  if (host != host_.get() || RoutePageEvent(base::as_string_view(message)) ||
      !protocol_reply_) {
    return;
  }
  auto response = base::JSONReader::ReadDict(base::as_string_view(message),
                                             base::JSON_PARSE_RFC);
  if (!response || response->FindInt("id") != command_id_) {
    return;
  }
  base::DictValue result;
  if (auto* dict = response->FindDict("result")) {
    result = std::move(*dict);
  } else {
    result.Set("error", true);
  }
  // Leave Chromium's DevTools dispatch stack before running the continuation.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<BrowserService> service,
                        ProtocolReply reply, base::DictValue result) {
                       if (service) {
                         std::move(reply).Run(std::move(result));
                       }
                     },
                     weak_factory_.GetWeakPtr(), std::move(protocol_reply_),
                     std::move(result)));
}

void BrowserService::ObservePage() {
  settle_.Start(
      FROM_HERE, kSettle,
      base::BindOnce(&BrowserService::ReadTree, base::Unretained(this)));
}

void BrowserService::ReadTree() {
  if (StopForDialog()) {
    return;
  }
  if (navigation_ || web_contents()->IsLoading() || AwaitingRequests() ||
      GuardStarting(epoch_)) {
    ObservePage();
    return;
  }
  if (!ax_enabled_) {
    EnableDomains();
    return;
  }
  if (!actions_.empty() && (!quiet_ || quiet_document_ != document_)) {
    ReadMutations();
    return;
  }
  if (secrets_document_ != document_) {
    ReadSecretNames();
    return;
  }
  secrets_document_.reset();
  Send(kReadAX, {},
       base::BindOnce(&BrowserService::OnTree, base::Unretained(this),
                      document_));
}

BrowserService::Tree BrowserService::MakeTree(
    const base::ListValue& ax_nodes) const {
  Tree next;
  for (const auto& item : ax_nodes) {
    const auto* ax = item.GetIfDict();
    if (!ax || Text(*ax, "nodeId").empty()) {
      continue;
    }
    const std::string ax_id(Text(*ax, "nodeId"));
    const auto previous = tree_.refs_by_ax_id.find(ax_id);
    const int backend = ax->FindInt("backendDOMNodeId").value_or(0);
    const bool same = tree_document_ == document_ &&
                      previous != tree_.refs_by_ax_id.end() &&
                      tree_.nodes.at(previous->second).backend_id == backend;
    const std::string ref = same ? previous->second : NewRef();
    next.refs_by_ax_id.emplace(ax_id, ref);
    next.order.push_back(ref);
    auto json = base::DictValue()
                    .Set("ref", ref)
                    .Set("role", Text(*ax, "role.value"))
                    .Set("name", Text(*ax, "name.value"));
    if (const auto* value = ax->FindByDottedPath("value.value")) {
      // A field with no name can't be matched to the user's sensitive edits.
      const auto name = Text(*ax, "name.value");
      if (!sensitive_edit_labels_.contains(name) &&
          (!name.empty() || sensitive_edit_labels_.empty())) {
        json.Set("value", value->Clone());
      } else {
        json.Set("secret", true);
      }
    }
    // A password, one-time code or card field loses its value in every read,
    // whoever filled it: the vault, the user during a takeover or another
    // password manager. Codex redacts the same way.
    const auto label = Text(json, "name");
    if (IsSecretField(json) || FilledSecret(ref) ||
        (IsTextFieldRole(Text(json, "role")) && json.Find("value") &&
         secret_names_.contains(label))) {
      json.Remove("value");
      json.Set("secret", true);
    }
    if (const auto* props = ax->FindList("properties")) {
      for (const auto& prop : *props) {
        const auto* property = prop.GetIfDict();
        if (!property) {
          continue;
        }
        const auto name = Text(*property, "name");
        // A link's target tells the agent where it leads without a click.
        if (name == "disabled" || name == "checked" || name == "selected" ||
            name == "expanded" || name == "focused" || name == "readonly" ||
            (name == "url" && Text(json, "role") == "link")) {
          if (const auto* value = property->FindByDottedPath("value.value")) {
            json.Set(name, value->Clone());
          }
        }
      }
    }
    const bool ignored = ax->FindBool("ignored").value_or(false);
    json.Set("actionable", !ignored && backend != 0 &&
                               !json.FindBool("disabled").value_or(false));
    next.nodes.emplace(ref, Node{backend, std::move(json)});
  }
  for (const auto& item : ax_nodes) {
    const auto* ax = item.GetIfDict();
    const std::string id(ax ? Text(*ax, "nodeId") : std::string_view());
    const auto ref = next.refs_by_ax_id.find(id);
    if (ref == next.refs_by_ax_id.end()) {
      continue;
    }
    base::ListValue children;
    if (const auto* child_ids = ax->FindList("childIds")) {
      for (const auto& child : *child_ids) {
        const auto* child_id = child.GetIfString();
        const auto found = child_id ? next.refs_by_ax_id.find(*child_id)
                                    : next.refs_by_ax_id.end();
        if (found != next.refs_by_ax_id.end()) {
          children.Append(found->second);
        }
      }
    }
    next.nodes.at(ref->second).json.Set("children", std::move(children));
  }
  HideSecretText(next);
  return next;
}

base::DictValue BrowserService::Diff(const Tree& next) const {
  base::ListValue upsert;
  base::ListValue removed;
  for (const auto& ref : next.order) {
    const auto old = tree_.nodes.find(ref);
    const auto& current = next.nodes.at(ref).json;
    if (old == tree_.nodes.end() || old->second.json != current) {
      upsert.Append(current.Clone());
    }
  }
  for (const auto& ref : tree_.order) {
    if (!next.nodes.contains(ref)) {
      removed.Append(ref);
    }
  }
  return base::DictValue()
      .Set("upsert", std::move(upsert))
      .Set("removed", std::move(removed));
}

void BrowserService::OnTree(uint64_t document, base::DictValue result) {
  if (document != document_ || navigation_ || web_contents()->IsLoading() ||
      AwaitingRequests()) {
    ObservePage();
    return;
  }
  const auto* nodes = result.FindList("nodes");
  if (!nodes) {
    if (actions_.empty()) {
      Finish(JAAL_ERR_INTERNAL);
    } else {
      FinishBatch("snapshot_failed");
    }
    return;
  }
  Tree next = MakeTree(*nodes);
  if (actions_.empty()) {
    base::ListValue snapshot;
    for (const auto& ref : next.order) {
      snapshot.Append(next.nodes.at(ref).json.Clone());
    }
    tree_ = std::move(next);
    tree_document_ = document;
    Finish(JAAL_OK, base::DictValue().Set("nodes", std::move(snapshot)));
    return;
  }
  diffs_.Append(Diff(next));
  tree_ = std::move(next);
  tree_document_ = document;
  EmitAction(JAAL_BROWSER_ACTION_SETTLED, true);
  ++action_index_;
  NextAction();
}

}  // namespace jaal
