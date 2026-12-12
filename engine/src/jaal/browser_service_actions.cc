#include "jaal/browser_service.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <optional>
#include <utility>

#include "base/functional/bind.h"
#include "base/strings/string_util.h"
#include "build/build_config.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/host_zoom_map.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "jaal/agent_overlay.h"
#include "jaal/browser_request_guard.h"
#include "jaal/browser_service_protocol.h"
#include "jaal/vault.h"
#include "third_party/blink/public/common/page/page_zoom.h"
#include "ui/gfx/geometry/rect.h"

namespace jaal {
using namespace browser_service_protocol;

namespace {
base::DictValue BackendNode(int id) {
  return base::DictValue().Set("backendNodeId", id);
}

}  // namespace

void BrowserService::NextAction() {
  if (action_index_ == actions_.size()) {
    FinishBatch();
    return;
  }
  action_document_ = tree_document_;
  // Each action gets the whole timeout. With up to 2 s of request waits per
  // action, a long batch would otherwise time out and end the lease.
  if (timeout_.IsRunning()) {
    timeout_.Reset();
  }
  const auto& action = actions_[action_index_];
  // An open dialog blocks the page and any tab checks, so answering it
  // skips CheckAction; HandleDialog checks the lease itself.
  if (action.type == "dialog") {
    HandleDialog();
    return;
  }
  if (StopForDialog() || !CheckAction()) {
    return;
  }
  const auto found = tree_.nodes.find(action.ref);
  if (found == tree_.nodes.end()) {
    FinishBatch("stale_ref");
    return;
  }
  const Node& node = found->second;
  const auto role = Text(node.json, "role");
  if (!node.json.FindBool("actionable").value_or(false) || role == "Iframe" ||
      role == "IframePresentational" ||
      (action.type == "fill" && !IsTextFieldRole(role))) {
    FinishBatch("unsupported_target");
    return;
  }
  if (action.type == "fill") {
    Send(kDescribeNode, BackendNode(node.backend_id),
         base::BindOnce(
             [](BrowserService* service, int backend_id, bool secret,
                bool choice, base::DictValue result) {
               if (!service->CheckAction()) {
                 return;
               }
               const auto* described = result.FindDict("node");
               if (!described) {
                 service->FinishBatch("stale_ref");
                 return;
               }
               // A <select> is a combobox too, and its wrapper can carry the
               // role; only the element that takes text can be filled.
               const auto tag = Text(*described, "nodeName");
               bool editable = !choice || tag == "INPUT" || tag == "TEXTAREA";
               if (const auto* attributes = described->FindList("attributes")) {
                 for (size_t index = 0; index + 1 < attributes->size(); index += 2) {
                   const auto& name = (*attributes)[index];
                   const auto& value = (*attributes)[index + 1];
                   editable |= name.is_string() &&
                               name.GetString() == "contenteditable" &&
                               value.is_string() && value.GetString() != "false";
                   if (!secret && name.is_string() && name.GetString() == "type" &&
                       value.is_string() &&
                       base::EqualsCaseInsensitiveASCII(value.GetString(), "password")) {
                     service->FinishBatch("Use sign_in");
                     return;
                   }
                 }
               }
               if (!editable) {
                 service->FinishBatch("unsupported_target");
                 return;
               }
               service->ScrollToNode(backend_id);
             },
             base::Unretained(this), node.backend_id, action.secret,
             role == "combobox" || role == "spinbutton"));
  } else {
    ScrollToNode(node.backend_id);
  }
}

jaal_status BrowserService::FillSecret(uint64_t epoch,
                                       std::string ref,
                                       std::string value,
                                       Reply reply) {
  if (jaal_status status = CheckLease(epoch); status != JAAL_OK) {
    return status;
  }
  if (reply_) {
    return JAAL_ERR_DENIED;
  }
  if (ref.empty() || value.empty() || value.size() > 4096) {
    return JAAL_ERR_INVALID;
  }
  actions_.clear();
  actions_.push_back(Action{.type = "fill",
                            .ref = std::move(ref),
                            .argument = std::move(value),
                            .secret = true});
  agent_drives_ = true;
  Begin(std::move(reply));
  NextAction();
  return JAAL_OK;
}

void BrowserService::FinishBatch(std::string_view stopped) {
  const bool dispatched = action_dispatched_;
  if (dispatched) {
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
  // A secret that went in counts as filled even when the form then submits
  // itself and leaves, as one-time code forms do.
  if (!actions_.empty() && actions_.front().secret && dispatched &&
      commands_.empty() && stopped != "input_failed" &&
      stopped != "focus_left_document") {
    result.Set("typed", true);
  }
  // Each finished action's diff was read once its DOM went quiet, so the
  // caller needn't sample the page again.
  result.Set("settle", "dom");
  Finish(JAAL_OK, std::move(result));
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
  double left = x, right = x, top = y, bottom = y;
  for (size_t i = 0; i < quad->size(); i += 2) {
    left = std::min(left, (*quad)[i].GetDouble());
    right = std::max(right, (*quad)[i].GetDouble());
    top = std::min(top, (*quad)[i + 1].GetDouble());
    bottom = std::max(bottom, (*quad)[i + 1].GetDouble());
  }
  if (!std::isfinite(left) || !std::isfinite(top) || !std::isfinite(right) ||
      !std::isfinite(bottom) || left < -100000 || top < -100000 ||
      right > 100000 || bottom > 100000) {
    FinishBatch("target_unavailable");
    return;
  }
  const double zoom = blink::ZoomLevelToZoomFactor(
      content::HostZoomMap::GetZoomLevel(web_contents()));
  action_rect_ = {static_cast<int>(left * zoom), static_cast<int>(top * zoom),
                  static_cast<int>(std::ceil((right - left) * zoom)),
                  static_cast<int>(std::ceil((bottom - top) * zoom))};
  const auto& action = actions_[action_index_];
  if (action.type != "click" && action.type != "scroll" &&
      action.type != "hover") {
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
             if (!hit || Text(result, "frameId") != frame) {
               service->FinishBatch("target_obscured");
             } else if (service->ContainsNode(node, *hit)) {
               service->PrepareInput(backend, x, y);
             } else if (Text(node.json, "role") == "StaticText") {
               // CDP reports the text node's DOM parent as the hit. Check
               // its immediate children because the AX tree can omit it.
               service->Send(
                   kDescribeNode, BackendNode(*hit).Set("depth", 1),
                   base::BindOnce(&BrowserService::CheckTextHit,
                                  base::Unretained(service), backend, x, y));
             } else {
               service->FinishBatch("target_obscured");
             }
           },
           base::Unretained(this), backend_id, x, y));
}

void BrowserService::CheckTextHit(int backend_id,
                                  double x,
                                  double y,
                                  base::DictValue result) {
  if (!CheckAction()) {
    return;
  }
  const auto* hit = result.FindDict("node");
  const auto* children = hit ? hit->FindList("children") : nullptr;
  if (!children ||
      !std::ranges::any_of(*children, [backend_id](const auto& child) {
        const auto* node = child.GetIfDict();
        return node && node->FindInt("nodeType") == 3 &&
               node->FindInt("backendNodeId") == backend_id;
      })) {
    FinishBatch("target_obscured");
    return;
  }
  PrepareInput(backend_id, x, y);
}

void BrowserService::PrepareInput(int backend_id, double x, double y) {
  if (!CheckAction()) {
    return;
  }
  const auto& action = actions_[action_index_];
  const auto mouse = [x, y](std::string_view type) {
    return base::DictValue().Set("type", type).Set("x", x).Set("y", y);
  };
  if (action.type == "hover" || (action.type == "click" && !action.moved)) {
    // Menus that open on hover, and buttons that track the pointer, need the
    // move a real click starts with. The move can also reveal an overlay, so
    // a click checks the hit again before it presses.
    commands_.push_back({kMouse, mouse("mouseMoved")});
    if (action.type == "click") {
      actions_[action_index_].moved = true;
      recheck_ = backend_id;
    }
  } else if (action.type == "click") {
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
      // Typing replaces the selection. In an empty combobox, Backspace often
      // removes the last chip already chosen.
      if (action.argument.empty() ||
          Text(tree_.nodes.at(action.ref).json, "role") != "combobox") {
        QueueKey("Backspace");
      }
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
    if (recheck_) {
      const int backend_id = *recheck_;
      recheck_.reset();
      ReadBox(backend_id);
      return;
    }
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
  if (command.method == kInsertText && actions_[action_index_].secret) {
    // From here the page holds the value: mask its field and seal the tab,
    // as vault_fill does. A fill that stopped earlier leaves both alone.
    secret_nodes_.insert(
        tree_.nodes.at(actions_[action_index_].ref).backend_id);
    secret_value_ = actions_[action_index_].argument;
    if (auto* vault = VaultTab::FromWebContents(web_contents())) {
      vault->SealForValue();
    }
  }
  if (!action_dispatched_) {
    EmitAction(JAAL_BROWSER_ACTION_DISPATCHED, false);
    action_started_ = base::TimeTicks::Now();
    ForgetOldRequests();
    StartQuietWait();
  }
  last_input_ = base::TimeTicks::Now();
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

void BrowserService::EmitAction(jaal_browser_action_phase phase, bool ok) {
  const auto& type = actions_[action_index_].type;
  const auto kind = type == "click" ? JAAL_BROWSER_ACTION_CLICK :
      type == "fill" ? JAAL_BROWSER_ACTION_FILL :
      type == "select" ? JAAL_BROWSER_ACTION_SELECT :
      type == "press" || type == "dialog" ? JAAL_BROWSER_ACTION_PRESS :
      // A hover is pointer input with no click, which the live view draws
      // like a scroll: the target's box with no press.
      JAAL_BROWSER_ACTION_SCROLL;
  const auto rect = kind == JAAL_BROWSER_ACTION_PRESS ? jaal_rect{} : action_rect_;
  lease_event_.Run({.kind = JAAL_EVENT_BROWSER_ACTION, .lease_epoch = epoch_,
                    .action_kind = kind, .action_phase = phase,
                    .action_rect = rect, .action_ok = static_cast<uint8_t>(ok)});
  action_dispatched_ = phase == JAAL_BROWSER_ACTION_DISPATCHED;
  if (action_dispatched_ && overlay_ && rect.width > 0 && rect.height > 0) {
    overlay_->Target(rect, kind == JAAL_BROWSER_ACTION_CLICK, false);
    UpdateOverlay();
  }
}

}  // namespace jaal
