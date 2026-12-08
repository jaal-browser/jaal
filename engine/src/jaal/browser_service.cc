#include "jaal/browser_service.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <optional>
#include <utility>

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
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "jaal/browser_request_guard.h"
#include "jaal/vault.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "ui/gfx/geometry/rect.h"
#include "ui/gfx/geometry/size.h"

namespace jaal {
namespace {

constexpr std::string_view kReadAX = "Accessibility.getFullAXTree";
constexpr std::string_view kEnableAX = "Accessibility.enable";
constexpr std::string_view kScrollToNode = "DOM.scrollIntoViewIfNeeded";
constexpr std::string_view kDescribeNode = "DOM.describeNode";
constexpr std::string_view kReadBox = "DOM.getBoxModel";
constexpr std::string_view kHitTest = "DOM.getNodeForLocation";
constexpr std::string_view kLayout = "Page.getLayoutMetrics";
constexpr std::string_view kScreenshot = "Page.captureScreenshot";
constexpr std::string_view kFocus = "DOM.focus";
constexpr std::string_view kMouse = "Input.dispatchMouseEvent";
constexpr std::string_view kKey = "Input.dispatchKeyEvent";
constexpr std::string_view kInsertText = "Input.insertText";
constexpr auto kMethods = std::to_array<std::string_view>(
    {kEnableAX, kReadAX, kScrollToNode, kReadBox, kHitTest, kLayout, kFocus,
     kMouse, kKey, kInsertText, kScreenshot, kDescribeNode});

constexpr auto kSettle = base::Milliseconds(120);
constexpr auto kRequestTimeout = base::Seconds(15);

bool LeasableUrl(const GURL& url) {
  constexpr std::array<std::string_view, 0> kNeverForAgents = {};
  return url.SchemeIsHTTPOrHTTPS() &&
         !url.DomainIs("chromewebstore.google.com") &&
         !url.DomainIs("chrome.google.com") && url.host() != "jaal" &&
         std::ranges::find(kNeverForAgents, url.host()) == kNeverForAgents.end();
}

struct Key {
  std::string_view name;
  int windows_code;
  std::string_view text = {};
};

std::optional<Key> LookupKey(std::string_view name) {
  constexpr Key keys[] = {
      {"Enter", 13, "\r"}, {"Tab", 9},       {"Escape", 27},
      {" ", 32, " "},      {"Backspace", 8}, {"Delete", 46},
      {"ArrowLeft", 37},   {"ArrowUp", 38},  {"ArrowRight", 39},
      {"ArrowDown", 40},   {"Home", 36},     {"End", 35},
      {"PageUp", 33},      {"PageDown", 34}};
  for (const auto& key : keys) {
    if (key.name == name) {
      return key;
    }
  }
  if (name.size() == 1 && name[0] >= 'a' && name[0] <= 'z') {
    return Key{name, name[0] - 'a' + 'A', name};
  }
  if (name.size() == 1 && name[0] >= '0' && name[0] <= '9') {
    return Key{name, name[0], name};
  }
  return std::nullopt;
}

std::string_view Text(const base::DictValue& dict, std::string_view field) {
  const std::string* value = dict.FindStringByDottedPath(field);
  return value ? std::string_view(*value) : std::string_view();
}

base::DictValue BackendNode(int id) {
  return base::DictValue().Set("backendNodeId", id);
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
  if (jaal_status status = CheckLease(epoch); status != JAAL_OK) {
    return status;
  }
  if (reply_) {
    return JAAL_ERR_DENIED;
  }
  Begin(std::move(reply));
  ObservePage();
  return JAAL_OK;
}

jaal_status BrowserService::Screenshot(uint64_t epoch, Reply reply) {
  if (jaal_status status = CheckLease(epoch); status != JAAL_OK) {
    return status;
  }
  if (reply_ || navigation_) {
    return JAAL_ERR_DENIED;
  }
  Begin(std::move(reply));
  Send(kScreenshot,
       base::DictValue()
           .Set("format", "png")
           .Set("captureBeyondViewport", false),
       base::BindOnce(
           [](BrowserService* service, uint64_t document,
              base::DictValue result) {
             if (service->document_ != document || service->navigation_) {
               service->Finish(JAAL_ERR_CANCELLED);
               return;
             }
             const auto* data = result.FindString("data");
             if (!data || data->empty() || data->size() > 4 * 1024 * 1024) {
               service->Finish(JAAL_ERR_INTERNAL);
               return;
             }
             service->Finish(JAAL_OK, base::DictValue().Set("png", *data));
           },
           base::Unretained(this), document_));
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
    if (action.ref.empty()) {
      return JAAL_ERR_INVALID;
    }
    if (action.type == "fill" || action.type == "press" ||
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
    } else if (action.type != "click") {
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
  actions_.clear();
  commands_.clear();
  action_index_ = 0;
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
  auto result = base::DictValue().Set("diffs", std::move(diffs_));
  if (!stopped.empty()) {
    result.Set("stopped", stopped);
  }
  Finish(JAAL_OK, std::move(result));
}

bool BrowserService::Allows(const GURL& url) const {
  return LeasableUrl(url) && url::Origin::Create(url) == origin_;
}

bool BrowserService::MayAttachToURL(const GURL& url, bool is_webui) {
  return !is_webui && (Allows(url) ||
                      (initial_url_.is_valid() && (url.IsAboutBlank() || url.is_empty())));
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

void BrowserService::ReleaseSession() {
  if (auto host = std::move(host_)) {
    host->DetachClient(this);
  }
  capturer_.RunAndReset();
  ax_enabled_ = false;
}

void BrowserService::EndLease(jaal_status status) {
  if (!epoch_) {
    return;
  }
  const uint64_t epoch = epoch_;
  while (!approvals_.empty()) {
    ResolveApproval(epoch, approvals_.begin()->first, false);
  }
  epoch_ = 0;
  auto event = std::move(lease_event_);
  approval_event_.Reset();
  initial_navigation_.Stop();
  initial_url_ = GURL();
  request_guard_.reset();
  Finish(status);
  ReleaseSession();
  paused_ = false;
  navigation_ = 0;
  InvalidateRefs();
  tree_ = Tree();
  event.Run(JAAL_EVENT_BROWSER_LEASE_ENDED, epoch);
}

void BrowserService::AgentHostClosed(content::DevToolsAgentHost* host) {
  if (host == host_.get()) {
    host_.reset();
    EndLease(JAAL_ERR_GONE);
  }
}

void BrowserService::DidStartNavigation(content::NavigationHandle* navigation) {
  if (!epoch_ || !navigation->IsInPrimaryMainFrame() ||
      navigation->IsSameDocument()) {
    return;
  }
  navigation_ = navigation->GetNavigationId();
  InvalidateRefs();
  DidRedirectNavigation(navigation);
}

void BrowserService::DidRedirectNavigation(
    content::NavigationHandle* navigation) {
  if (!epoch_ || !navigation->IsInPrimaryMainFrame() ||
      Allows(navigation->GetURL()) || approval_event_) {
    return;
  }
  if (!actions_.empty()) {
    FinishBatch("navigation_outside_grant");
  }
  EndLease(JAAL_ERR_DENIED);
}

void BrowserService::DidFinishNavigation(
    content::NavigationHandle* navigation) {
  if (navigation_ == navigation->GetNavigationId()) {
    navigation_ = 0;
  }
}

void BrowserService::PrimaryPageChanged(content::Page& page) {
  if (epoch_) {
    InvalidateRefs();
    const auto& current = web_contents()->GetPrimaryMainFrame()->GetLastCommittedURL();
    if (initial_url_.is_valid() && current.IsAboutBlank()) {
      return;
    }
    initial_url_ = GURL();
    if (!Allows(current)) {
      EndLease(JAAL_ERR_DENIED);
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
  EndLease(JAAL_ERR_GONE);
}

void BrowserService::DidGetUserInteraction(const blink::WebInputEvent& event) {
  using Type = blink::WebInputEvent::Type;
  const auto type = event.GetType();
  if (!epoch_ || paused_ ||
      (event.GetModifiers() & blink::WebInputEvent::kFromDebugger) ||
      (type != Type::kMouseDown && type != Type::kRawKeyDown &&
       type != Type::kKeyDown && type != Type::kTouchStart &&
       type != Type::kGestureTapDown)) {
    return;
  }
  Pause(epoch_);
}

jaal_status BrowserService::Pause(uint64_t epoch) {
  if (!epoch_ || epoch != epoch_) {
    return JAAL_ERR_GONE;
  }
  if (paused_) {
    return JAAL_OK;
  }
  paused_ = true;
  InvalidateRefs();
  if (!actions_.empty()) {
    FinishBatch("taken_over");
  } else {
    Finish(JAAL_ERR_DENIED);
  }
  if (!approval_event_) {
    ReleaseSession();
  }
  lease_event_.Run(JAAL_EVENT_BROWSER_LEASE_PAUSED, epoch_);
  return JAAL_OK;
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
  if (host != host_.get() || !protocol_reply_) {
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
  if (navigation_ || web_contents()->IsLoading()) {
    ObservePage();
    return;
  }
  if (!ax_enabled_) {
    Send(kEnableAX, {},
         base::BindOnce(
             [](BrowserService* service, base::DictValue result) {
               if (result.Find("error")) {
                 service->Finish(JAAL_ERR_INTERNAL);
                 return;
               }
               service->ax_enabled_ = true;
               service->ReadTree();
             },
             base::Unretained(this)));
    return;
  }
  Send(kReadAX, {},
       base::BindOnce(&BrowserService::OnTree, base::Unretained(this),
                      document_));
}

BrowserService::Tree BrowserService::MakeTree(
    const base::ListValue& ax_nodes) const {
  Tree next;
  // While the vault's fill is on the page, secret fields lose their value.
  const bool sealed = VaultTab::IsSealed(web_contents());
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
      json.Set("value", value->Clone());
    }
    if (sealed && IsSecretField(json)) {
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
        if (name == "disabled" || name == "checked" || name == "selected" ||
            name == "expanded" || name == "focused" || name == "readonly") {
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
  if (document != document_ || navigation_ || web_contents()->IsLoading()) {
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
  ++action_index_;
  NextAction();
}

void BrowserService::NextAction() {
  if (action_index_ == actions_.size()) {
    FinishBatch();
    return;
  }
  action_document_ = tree_document_;
  if (!CheckAction()) {
    return;
  }
  const auto& action = actions_[action_index_];
  const auto found = tree_.nodes.find(action.ref);
  if (found == tree_.nodes.end()) {
    FinishBatch("stale_ref");
    return;
  }
  const Node& node = found->second;
  const auto role = Text(node.json, "role");
  if (!node.json.FindBool("actionable").value_or(false) || role == "Iframe" ||
      role == "IframePresentational" ||
      (action.type == "fill" && role != "textbox" && role != "searchbox")) {
    FinishBatch("unsupported_target");
    return;
  }
  if (action.type == "fill") {
    Send(kDescribeNode, BackendNode(node.backend_id),
         base::BindOnce(
             [](BrowserService* service, int backend_id, base::DictValue result) {
               if (!service->CheckAction()) {
                 return;
               }
               const auto* described = result.FindDict("node");
               if (!described) {
                 service->FinishBatch("stale_ref");
                 return;
               }
               if (const auto* attributes = described->FindList("attributes")) {
                 for (size_t index = 0; index + 1 < attributes->size(); index += 2) {
                   const auto& name = (*attributes)[index];
                   const auto& value = (*attributes)[index + 1];
                   if (name.is_string() && name.GetString() == "type" &&
                       value.is_string() &&
                       base::EqualsCaseInsensitiveASCII(value.GetString(), "password")) {
                     service->FinishBatch("Use sign_in");
                     return;
                   }
                 }
               }
               service->ScrollToNode(backend_id);
             },
             base::Unretained(this), node.backend_id));
  } else {
    ScrollToNode(node.backend_id);
  }
}

void BrowserService::ScrollToNode(int backend_id) {
  Send(kScrollToNode, BackendNode(backend_id),
       base::BindOnce(
           [](BrowserService* service, int backend_id, base::DictValue result) {
             if (result.Find("error")) {
               service->FinishBatch("stale_ref");
               return;
             }
             service->ReadBox(backend_id);
           },
           base::Unretained(this), backend_id));
}

bool BrowserService::CheckAction() {
  if (CheckLease(epoch_) != JAAL_OK) {
    FinishBatch("lease_unavailable");
    return false;
  }
  if (navigation_ || action_document_ != document_) {
    FinishBatch("stale_ref");
    return false;
  }
  auto* tab = tabs::TabInterface::MaybeGetFromContents(web_contents());
  if (!tab || tab->IsBlocked()) {
    FinishBatch("page_blocked");
    return false;
  }
  return true;
}

void BrowserService::ReadBox(int backend_id) {
  if (CheckAction()) {
    Send(kReadBox, BackendNode(backend_id),
         base::BindOnce(&BrowserService::AtBox, base::Unretained(this),
                        backend_id));
  }
}

void BrowserService::AtBox(int backend_id, base::DictValue result) {
  if (!CheckAction()) {
    return;
  }
  const auto* model = result.FindDict("model");
  const auto* quad = model ? model->FindList("border") : nullptr;
  if (!quad || quad->size() != 8) {
    FinishBatch("target_unavailable");
    return;
  }
  const double x = ((*quad)[0].GetDouble() + (*quad)[2].GetDouble() +
                    (*quad)[4].GetDouble() + (*quad)[6].GetDouble()) /
                   4;
  const double y = ((*quad)[1].GetDouble() + (*quad)[3].GetDouble() +
                    (*quad)[5].GetDouble() + (*quad)[7].GetDouble()) /
                   4;
  if (!std::isfinite(x) || !std::isfinite(y) || x < 0 || y < 0 || x > 100000 ||
      y > 100000) {
    FinishBatch("target_unavailable");
    return;
  }
  const auto& action = actions_[action_index_];
  if (action.type != "click" && action.type != "scroll") {
    PrepareInput(backend_id, x, y);
    return;
  }
  Send(kLayout, {},
       base::BindOnce(&BrowserService::CheckHit, base::Unretained(this),
                      backend_id, x, y));
}

void BrowserService::CheckHit(int backend_id,
                              double x,
                              double y,
                              base::DictValue metrics) {
  if (!CheckAction()) {
    return;
  }
  const auto* viewport = metrics.FindDict("cssVisualViewport");
  if (!viewport || x >= viewport->FindDouble("clientWidth").value_or(0) ||
      y >= viewport->FindDouble("clientHeight").value_or(0)) {
    FinishBatch("target_unavailable");
    return;
  }
  // DOM.getBoxModel is in viewport coordinates. Hit testing expects the
  // point in the document, including any scroll caused by the action.
  const double page_x = viewport->FindDouble("pageX").value_or(0) +
                        viewport->FindDouble("offsetX").value_or(0);
  const double page_y = viewport->FindDouble("pageY").value_or(0) +
                        viewport->FindDouble("offsetY").value_or(0);
  Send(kHitTest,
       base::DictValue()
           .Set("x", static_cast<int>(x + page_x))
           .Set("y", static_cast<int>(y + page_y)),
       base::BindOnce(
           [](BrowserService* service, int backend, double x, double y,
              base::DictValue result) {
             if (!service->CheckAction()) {
               return;
             }
             const auto hit = result.FindInt("backendNodeId");
             const auto& ref = service->actions_[service->action_index_].ref;
             const auto& node = service->tree_.nodes.at(ref);
             const auto frame = service->web_contents()
                                    ->GetPrimaryMainFrame()
                                    ->GetDevToolsFrameToken()
                                    .ToString();
             if (!hit || Text(result, "frameId") != frame ||
                 !service->ContainsNode(node, *hit)) {
               service->FinishBatch("target_obscured");
               return;
             }
             service->PrepareInput(backend, x, y);
           },
           base::Unretained(this), backend_id, x, y));
}

void BrowserService::PrepareInput(int backend_id, double x, double y) {
  if (!CheckAction()) {
    return;
  }
  const auto& action = actions_[action_index_];
  const auto mouse = [x, y](std::string_view type) {
    return base::DictValue().Set("type", type).Set("x", x).Set("y", y);
  };
  if (action.type == "click") {
    commands_.push_back({kMouse, mouse("mousePressed")
                                     .Set("button", "left")
                                     .Set("buttons", 1)
                                     .Set("clickCount", 1)});
    commands_.push_back({kMouse, mouse("mouseReleased")
                                     .Set("button", "left")
                                     .Set("buttons", 0)
                                     .Set("clickCount", 1)});
  } else if (action.type == "scroll") {
    commands_.push_back({kMouse, mouse("mouseWheel")
                                     .Set("deltaX", action.dx)
                                     .Set("deltaY", action.dy)});
  } else {
    commands_.push_back({kFocus, BackendNode(backend_id)});
    if (action.type == "fill") {
      QueueKey("a", /*select_all=*/true);
      QueueKey("Backspace");
      if (!action.argument.empty()) {
        commands_.push_back(
            {kInsertText, base::DictValue().Set("text", action.argument)});
      }
    } else if (action.type == "press") {
      QueueKey(action.argument);
    } else {
      std::vector<std::string> options;
#if !BUILDFLAG(IS_MAC)
      const Node& node = tree_.nodes.at(action.ref);
      if (Text(node.json, "role") == "combobox") {
        FindOptions(node, options);
      }
#endif
      const auto option = std::ranges::find(options, action.argument);
      if (option == options.end() || option - options.begin() > 32 ||
          std::count(options.begin(), options.end(), action.argument) != 1) {
        FinishBatch("unsupported_option");
        return;
      }
      // Chromium's closed Windows menu list handles these keys itself and
      // fires the site's normal input and change events.
      QueueKey("Home");
      for (auto it = options.begin(); it != option; ++it) {
        QueueKey("ArrowDown");
      }
    }
  }
  RunCommands();
}

void BrowserService::FindOptions(const Node& node,
                                 std::vector<std::string>& options) const {
  for (const auto& child : *node.json.FindList("children")) {
    const auto& entry = tree_.nodes.at(child.GetString());
    if (Text(entry.json, "role") == "option") {
      if (!entry.json.FindBool("disabled").value_or(false)) {
        options.emplace_back(Text(entry.json, "name"));
      }
    } else {
      FindOptions(entry, options);
    }
  }
}

bool BrowserService::ContainsNode(const Node& node, int backend_id) const {
  if (node.backend_id == backend_id) {
    return true;
  }
  // A click on a button's label or a wheel event above a child is still
  // input to the requested element. A different subtree is an obstruction.
  const auto* children = node.json.FindList("children");
  return std::ranges::any_of(*children, [&](const base::Value& child) {
    return ContainsNode(tree_.nodes.at(child.GetString()), backend_id);
  });
}

void BrowserService::QueueKey(std::string_view key, bool select_all) {
  const Key spec = *LookupKey(key);
#if BUILDFLAG(IS_MAC)
  constexpr int kSelectAllModifier = 4;  // CDP Meta.
#else
  constexpr int kSelectAllModifier = 2;  // CDP Control.
#endif
  const int modifiers = select_all ? kSelectAllModifier : 0;
  auto params = base::DictValue()
                    .Set("key", spec.name)
                    .Set("windowsVirtualKeyCode", spec.windows_code)
                    .Set("modifiers", modifiers);
  auto down = params.Clone();
  down.Set("type", "keyDown");
  if (select_all) {
    down.Set("commands", base::ListValue().Append("SelectAll"));
  } else if (!spec.text.empty()) {
    down.Set("text", spec.text);
    down.Set("unmodifiedText", spec.text);
  }
  params.Set("type", "keyUp");
  commands_.push_back({kKey, std::move(down)});
  commands_.push_back({kKey, std::move(params)});
}

void BrowserService::RunCommands() {
  if (commands_.empty()) {
    ObservePage();
    return;
  }
  // Every input event has its own check. A mouse down, key down or focus
  // handler can navigate or yield before the next event is sent.
  if (!CheckAction()) {
    return;
  }
  Command command = std::move(commands_.front());
  commands_.pop_front();
  if (command.method == kKey || command.method == kInsertText) {
    const auto* focused = web_contents()->GetFocusedFrame();
    if (focused && focused != web_contents()->GetPrimaryMainFrame()) {
      FinishBatch("focus_left_document");
      return;
    }
  }
  Send(command.method, std::move(command.params),
       base::BindOnce(
           [](BrowserService* service, base::DictValue result) {
             if (result.Find("error")) {
               service->FinishBatch("input_failed");
               return;
             }
             service->RunCommands();
           },
           base::Unretained(this)));
}

}  // namespace jaal
