#include "jaal/browser_service.h"

#include <algorithm>
#include <array>
#include <string>
#include <utility>

#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "content/public/browser/visibility.h"
#include "content/public/browser/web_contents.h"
#include "base/strings/string_util.h"
#include "base/task/single_thread_task_runner.h"
#include "jaal/browser_service_protocol.h"
#include "url/gurl.h"
#include "url/origin.h"

namespace jaal {
using namespace browser_service_protocol;

namespace {

// Requests that start this soon after an action's first input belong to it.
// Later ones (polling, analytics) don't hold the settle.
constexpr auto kRequestWindow = base::Milliseconds(500);
// The longest an action waits for its requests, as docs/ai.md decides.
constexpr auto kRequestBudget = base::Seconds(2);
constexpr size_t kMaxRequests = 512;
constexpr size_t kMaxDialogMessage = 500;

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
  if (method == "Page.javascriptDialogOpening") {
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
    if (requests_.size() < kMaxRequests) {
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
  if (actions_.empty()) {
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
  Send(kHandleDialog, std::move(params),
       base::BindOnce(
           [](BrowserService* service, base::DictValue result) {
             if (result.Find("error")) {
               service->FinishBatch("dialog_failed");
               return;
             }
             service->dialog_.reset();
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
  const auto message = base::DictValue()
                           .Set("id", ++command_id_)
                           .Set("method", kHandleDialog)
                           .Set("params", base::DictValue().Set("accept", false));
  std::string bytes;
  if (base::JSONWriter::Write(message, &bytes)) {
    auto host = host_;
    host->DispatchProtocolMessage(this, base::as_byte_span(bytes));
  }
}

bool BrowserService::AwaitingRequests() const {
  if (actions_.empty() || action_started_.is_null() ||
      base::TimeTicks::Now() - action_started_ >= kRequestBudget) {
    return false;
  }
  return std::ranges::any_of(requests_, [this](const auto& request) {
    return request.second >= action_started_ &&
           request.second - action_started_ <= kRequestWindow;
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

}  // namespace jaal
