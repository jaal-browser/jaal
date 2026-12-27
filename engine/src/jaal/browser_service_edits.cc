#include "jaal/browser_service.h"

#include <utility>

#include "base/auto_reset.h"
#include "base/functional/bind.h"
#include "base/json/json_writer.h"
#include "base/task/bind_post_task.h"
#include "base/task/single_thread_task_runner.h"
#include "chrome/common/chrome_isolated_world_ids.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "jaal/agent_files.h"
#include "jaal/browser_request_guard.h"
#include "jaal/browser_service_protocol.h"
#include "mojo/public/cpp/bindings/callback_helpers.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "ui/gfx/geometry/rect.h"

namespace jaal {
namespace {
// Keep the baseline in an isolated world so sensitive values never leave the
// renderer and site code cannot replace the built-in DOM accessors.
constexpr std::u16string_view kReadControls =
    uR"JS(
(baseline => {
  const state = globalThis[Symbol.for("jaal.pausedControls")] ??= new Map();
  if (baseline) state.clear();
  const changes = [];
  const controls = document.querySelectorAll('input, textarea, select');
  for (const control of Array.from(controls).slice(0, 512)) {
    const type = control.type;
    if (['hidden', 'file', 'button', 'submit', 'reset', 'image'].includes(type)) continue;
    const label = (control.labels?.[0]?.textContent || control.ariaLabel ||
                   control.name || control.id || 'Field').trim().slice(0, 120);
    // The snapshot names a field by its accessibility name, which can come
    // from any of these, so a sensitive edit hides the value under each.
    const text = (value) => (value || '').replace(/\s+/g, ' ').trim().slice(0, 120);
    const names = () => [label, Array.from(control.labels ?? [], (item) => item.textContent).join(' '),
      ...Array.from(control.labels ?? [], (item) => item.textContent),
      control.ariaLabel, control.placeholder, control.title, control.name, control.id,
      (control.getAttribute('aria-labelledby') || '').split(/\s+/)
        .map((id) => document.getElementById(id)?.textContent || '').join(' ')]
      .map(text).filter(Boolean);
    const sensitive = type === 'password' ||
      /one-time-code|current-password|new-password|cc-/i.test(control.autocomplete) ||
      /password|passcode|(?:^|[^a-z])otp(?:$|[^a-z])|verification.?code|security.?code/i
        .test([label, control.id, control.name].join(' '));
    const value = ['checkbox', 'radio'].includes(type) ?
        String(control.checked) : control.value;
    if (baseline) {
      state.set(control, {value, sensitive});
    } else if (state.has(control) && state.get(control).value !== value) {
      const before = state.get(control);
      changes.push(sensitive || before.sensitive ?
        {label, sensitive: true, names: [...new Set(names())]} :
        {label, before: before.value.slice(0, 2048), after: value.slice(0, 2048),
         sensitive: false});
    }
  }
  return changes;
})
)JS";

}  // namespace

void BrowserService::DidGetUserInteraction(const blink::WebInputEvent& event) {
  if (!IsUserInput(event)) {
    return;
  }
  agent_drives_ = false;
  if (epoch_ && !paused_) {
    Pause(epoch_);
  }
}

jaal_status BrowserService::Pause(uint64_t epoch) {
  if (!epoch_ || epoch != epoch_) {
    return JAAL_ERR_GONE;
  }
  if (paused_) {
    return JAAL_OK;
  }
  paused_ = true;
  // The user takes over, and may need to hear the page (an audio CAPTCHA).
  if (std::exchange(muted_for_lease_, false)) {
    base::AutoReset<bool> setting(&setting_mute_, true);
    web_contents()->SetAudioMuted(false);
  }
  UpdateOverlay();
  InvalidateRefs();
  changed_fields_.clear();
  previous_document_edits_.clear();
  paused_navigations_.clear();
  paused_submits_.clear();
  edit_count_ = 0;
  edits_changed_ = false;
  ReadChanges(true);
  edits_timer_.Start(
      FROM_HERE, base::Milliseconds(100),
      base::BindRepeating(
          [](BrowserService* service) {
            if (!service->reading_edits_ && !service->navigation_) {
              service->ReadChanges(false);
            }
            service->EmitChanges();
          },
          base::Unretained(this)));
  if (!actions_.empty()) {
    FinishBatch("taken_over");
  } else {
    Finish(JAAL_ERR_DENIED);
  }
  if (!approval_event_) {
    ReleaseSession();
  }
  lease_event_.Run(
      {.kind = JAAL_EVENT_BROWSER_LEASE_PAUSED, .lease_epoch = epoch_});
  return JAAL_OK;
}

jaal_status BrowserService::Resume(uint64_t epoch, uint64_t new_epoch) {
  if (!epoch_ || epoch != epoch_) {
    return JAAL_ERR_GONE;
  }
  const auto* tab = tabs::TabInterface::MaybeGetFromContents(web_contents());
  const auto* frame = web_contents()->GetPrimaryMainFrame();
  // An error page keeps the URL it failed to load, but not its origin.
  if (!paused_ || !tab || tab->IsBlocked() || web_contents()->IsLoading() ||
      !Allows(frame->GetLastCommittedURL()) || frame->IsErrorDocument() ||
      frame->GetLastCommittedOrigin() != origin_ ||
      (request_guard_ && !request_guard_->Ready())) {
    return JAAL_ERR_DENIED;
  }
  if (!host_) {
    auto host = content::DevToolsAgentHost::GetOrCreateFor(web_contents());
    if (!host->AttachClient(this)) {
      return JAAL_ERR_DENIED;
    }
    host_ = std::move(host);
    SendAside(browser_service_protocol::kEnablePage, {});
    SendAside(browser_service_protocol::kFocusEmulation,
              base::DictValue().Set("enabled", true));
    capturer_ = web_contents()->IncrementCapturerCount(
        gfx::Size(), /*stay_hidden=*/true, /*stay_awake=*/true,
        /*is_activity=*/false);
  }
  // A request held under the old epoch must not be approved under the new one.
  while (!approvals_.empty()) {
    ResolveApproval(epoch, approvals_.begin()->first, false);
  }
  ResetEditTracking();
  paused_ = false;
  agent_drives_ |= !approval_event_.is_null();
  epoch_ = new_epoch;
  InvalidateRefs();
  UpdateOverlay();
  return JAAL_OK;
}

jaal_status BrowserService::Changes(uint64_t epoch, Reply reply) {
  if (!epoch_ || epoch != epoch_) {
    return JAAL_ERR_GONE;
  }
  if (!paused_) {
    return JAAL_ERR_DENIED;
  }
  ReadChanges(false, std::move(reply));
  return JAAL_OK;
}

void BrowserService::ReadChanges(bool baseline, Reply reply) {
  auto* frame = web_contents()->GetPrimaryMainFrame();
  if (!frame->IsRenderFrameLive() || !Allows(frame->GetLastCommittedURL())) {
    if (reply) {
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE,
          base::BindOnce(std::move(reply), JAAL_ERR_GONE, std::string()));
    }
    return;
  }
  reading_edits_ = true;
  reading_document_ = document_;
  std::u16string script(kReadControls);
  script += baseline ? u"(true)" : u"(false)";
  // A navigation or renderer exit can drop the frame's Mojo callback.
  // Preserve the API's one asynchronous reply per accepted changes call.
  frame->ExecuteJavaScriptInIsolatedWorld(
      script,
      mojo::WrapCallbackWithDefaultInvokeIfNotRun(
          base::BindPostTaskToCurrentDefault(base::BindOnce(
              [](base::WeakPtr<BrowserService> service, uint64_t epoch,
                 uint64_t document, Reply reply, base::Value result) {
                if (service) {
                  service->OnChanges(epoch, document, std::move(reply),
                                     std::move(result));
                } else if (reply) {
                  std::move(reply).Run(JAAL_ERR_GONE, {});
                }
              },
              approval_weak_factory_.GetWeakPtr(), epoch_, document_,
              std::move(reply))),
          base::Value()),
      ISOLATED_WORLD_ID_CHROME_INTERNAL);
}

void BrowserService::OnChanges(uint64_t epoch,
                               uint64_t document,
                               Reply reply,
                               base::Value fields) {
  // A reply ends the read it answers even when document_ has moved on: a
  // navigation that starts but never commits moves it without a new page,
  // and the timer would wait on reading_edits_ for good.
  if (epoch == epoch_ && document == reading_document_) {
    reading_edits_ = false;
  }
  if (epoch != epoch_ || document != document_ || !paused_) {
    if (reply) {
      std::move(reply).Run(JAAL_ERR_CANCELLED, {});
    }
    return;
  }
  const bool have_fields = fields.is_list();
  if (have_fields) {
    auto list = std::move(fields).TakeList();
    for (auto& field : list) {
      auto* entry = field.GetIfDict();
      if (!entry) {
        continue;
      }
      // The other names stay in the engine; the changes JSON keeps one label.
      const auto names = entry->Extract("names");
      if (!entry->FindBool("sensitive").value_or(false)) {
        continue;
      }
      if (const auto* label = entry->FindString("label")) {
        sensitive_edit_labels_.insert(*label);
      }
      if (names && names->is_list()) {
        for (const auto& name : names->GetList()) {
          if (const auto* text = name.GetIfString()) {
            sensitive_edit_labels_.insert(*text);
          }
        }
      }
    }
    edits_changed_ |= changed_fields_ != list;
    changed_fields_ = std::move(list);
  }
  if (reply) {
    auto all_fields = previous_document_edits_.Clone();
    for (const auto& field : changed_fields_) {
      all_fields.Append(field.Clone());
    }
    std::string json;
    const bool ok =
        have_fields && base::JSONWriter::Write(
                           base::DictValue()
                               .Set("fields", std::move(all_fields))
                               .Set("navigations", paused_navigations_.Clone())
                               .Set("submits", paused_submits_.Clone()),
                           &json);
    std::move(reply).Run(ok ? JAAL_OK : JAAL_ERR_INTERNAL, std::move(json));
  }
}

void BrowserService::ResetEditTracking() {
  edits_timer_.Stop();
  reading_edits_ = false;
  auto* frame = web_contents()->GetPrimaryMainFrame();
  if (frame && frame->IsRenderFrameLive() &&
      Allows(frame->GetLastCommittedURL())) {
    frame->ExecuteJavaScriptInIsolatedWorld(
        uR"JS(globalThis[Symbol.for("jaal.pausedControls")]?.clear())JS", {},
        ISOLATED_WORLD_ID_CHROME_INTERNAL);
  }
}

void BrowserService::EmitChanges() {
  const uint32_t count = changed_fields_.size() +
                         previous_document_edits_.size() +
                         paused_navigations_.size() + paused_submits_.size();
  if (count != edit_count_ || edits_changed_) {
    edits_changed_ = false;
    edit_count_ = count;
    lease_event_.Run({.kind = JAAL_EVENT_BROWSER_USER_EDIT,
                      .lease_epoch = epoch_,
                      .edit_count = count});
  }
}

void BrowserService::DidFinishNavigation(
    content::NavigationHandle* navigation) {
  if ((!epoch_ || paused_) && navigation->HasCommitted() &&
      IsUserNavigation(*navigation)) {
    agent_drives_ = false;
    user_url_ = GURL();
  }
  if (paused_ && navigation->IsInPrimaryMainFrame() &&
      navigation->HasCommitted() && !navigation->IsErrorPage() &&
      Allows(navigation->GetURL())) {
    // A GET form can put its values in the query, including sensitive fields.
    GURL::Replacements clean;
    clean.ClearQuery();
    clean.ClearRef();
    const auto url = navigation->GetURL().ReplaceComponents(clean).spec();
    if (paused_navigations_.size() < 128) {
      paused_navigations_.Append(url);
      if (navigation->IsFormSubmission()) {
        paused_submits_.Append(base::DictValue()
            .Set("method", navigation->GetRequestMethod()).Set("url", url));
      }
    }
  }
  if (navigation_ == navigation->GetNavigationId()) {
    navigation_ = 0;
    // A navigation that never commits (a download, a 204) leaves the page
    // where it was.
    if (!navigation->HasCommitted()) {
      leaving_ = false;
      leaving_for_ = GURL();
    }
  }
  if (epoch_ && opening_navigation_ == navigation->GetNavigationId()) {
    opening_navigation_ = 0;
    const bool ok = navigation->HasCommitted() && !navigation->IsErrorPage();
    lease_event_.Run({.kind = JAAL_EVENT_BROWSER_ACTION, .lease_epoch = epoch_,
                      .action_kind = JAAL_BROWSER_ACTION_NAVIGATE,
                      .action_phase = JAAL_BROWSER_ACTION_SETTLED,
                      .action_ok = static_cast<uint8_t>(ok)});
    const bool no_page = !navigation->HasCommitted() && OpenedNoPage();
    if (no_page && navigation->IsDownload()) {
      // The download is about to ask the user through this lease, which goes
      // once they answer (ResolveApproval). One that never asks ends it here.
      opened_download_.Start(FROM_HERE, base::Seconds(5), this,
                             &BrowserService::EndUnopened);
    } else if (no_page) {
      // A 204 or a blocked redirect leaves the tab on about:blank,
      // where the lease can do nothing and whoever opened it would wait for a
      // page. Ending it destroys the guard, so not inside this callback.
      base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
          FROM_HERE,
          base::BindOnce(
              [](base::WeakPtr<BrowserService> service, uint64_t epoch) {
                if (service && service->epoch_ == epoch &&
                    !service->navigation_ && service->initial_url_.is_valid()) {
                  service->EndLease(JAAL_ERR_DENIED);
                }
              },
              approval_weak_factory_.GetWeakPtr(), epoch_));
    }
  }
}

}  // namespace jaal
