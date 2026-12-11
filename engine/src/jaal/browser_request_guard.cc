#include "jaal/browser_request_guard.h"

#include <algorithm>
#include <optional>
#include <string>
#include <utility>

#include "base/base64.h"
#include "base/command_line.h"
#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/json/json_writer.h"
#include "base/logging.h"
#include "base/strings/string_util.h"
#include "base/strings/string_view_util.h"
#include "base/task/single_thread_task_runner.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/web_contents.h"
#include "extensions/common/constants.h"
#include "jaal/browser_approval_navigation.h"
#include "jaal/browser_service.h"
#include "jaal/fetch_detach_policy.h"
#include "net/base/schemeful_site.h"
#include "url/gurl.h"
#include "url/url_constants.h"

namespace jaal {
namespace {

constexpr size_t kMaxBody = 64 * 1024;

bool TraceBrowserFetchForTesting() {
  const auto* command_line = base::CommandLine::ForCurrentProcess();
  return command_line->HasSwitch("jaal-skip-setup") &&
         command_line->HasSwitch("jaal-test-browser-fetch-log");
}

std::optional<std::string> RequestBytes(const base::DictValue& request) {
  std::string result;
  if (!request.FindBool("hasPostData").value_or(false)) {
    return result;
  }
  const auto* entries = request.FindList("postDataEntries");
  if (!entries || entries->empty()) {
    return std::nullopt;
  }
  for (const auto& entry : *entries) {
    const auto* data = entry.GetIfDict();
    const auto* bytes = data ? data->FindString("bytes") : nullptr;
    std::string decoded;
    if (!bytes || bytes->size() > 2 * kMaxBody ||
        !base::Base64Decode(*bytes, &decoded) ||
        decoded.size() > kMaxBody - result.size()) {
      return std::nullopt;
    }
    result.append(decoded);
  }
  return result;
}

}  // namespace

BrowserRequestGuard::BrowserRequestGuard(BrowserService& service,
                                         content::WebContents& contents,
                                         url::Origin origin)
    : service_(&service),
      context_(contents.GetBrowserContext()),
      page_(content::DevToolsAgentHost::GetOrCreateFor(&contents)),
      origin_(std::move(origin)) {}

BrowserRequestGuard::~BrowserRequestGuard() {
  if (observing_) {
    content::DevToolsAgentHost::RemoveObserver(this);
    content::EndGuardingServiceWorkers(context_, origin_);
  }
  DenyHeldRequests();
  auto targets = std::move(targets_);
  for (auto& [host, target] : targets) {
    host->DetachClient(this);
  }
  content::SetFailClosedFetchDetach(this, false);
}

void BrowserRequestGuard::Fail() {
  failed_ = true;
  service_->GuardFailed();
}

void BrowserRequestGuard::Start() {
  if (!content::BeginGuardingServiceWorkers(context_, origin_)) {
    Fail();
    return;
  }
  content::SetFailClosedFetchDetach(this, true);
  if (!Attach(page_.get())) {
    Fail();
  }
  observing_ = true;
  content::DevToolsAgentHost::AddObserver(this);
}

bool BrowserRequestGuard::Ready() const {
  return !failed_ && workers_to_attach_.empty() &&
         targets_.contains(page_.get()) &&
         std::ranges::all_of(
             targets_, [](const auto& entry) { return entry.second.ready; });
}

void BrowserRequestGuard::DenyHeldRequests() {
  for (auto& [host, target] : targets_) {
    while (!target.held.empty()) {
      Resolve(host, *target.held.begin(), false);
    }
  }
}

bool BrowserRequestGuard::Attach(content::DevToolsAgentHost* host) {
  if (targets_.contains(host)) {
    return true;
  }
  if (!host->AttachClient(this)) {
    return false;
  }
  const int id = ++sequence_;
  targets_.emplace(host, Target{base::WrapRefCounted(host), id});
  base::ListValue patterns;
  for (std::string_view type : {"Fetch", "XHR", "Other"}) {
    patterns.Append(base::DictValue().Set("resourceType", type));
  }
  Send(host, id, "Fetch.enable",
       base::DictValue().Set("patterns", std::move(patterns)));
  return true;
}

void BrowserRequestGuard::ObserveWorker(content::DevToolsAgentHost* host) {
  if (host->GetType() != content::DevToolsAgentHost::kTypeServiceWorker ||
      host->GetBrowserContext() != context_ ||
      url::Origin::Create(host->GetURL()) != origin_ ||
      targets_.contains(host) || !workers_to_attach_.insert(host->GetId()).second) {
    return;
  }
  // Creation notifications can arrive inside the worker host constructor,
  // before Chromium binds its factory updater. Attach on the next UI task.
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&BrowserRequestGuard::AttachWorker,
                                weak_factory_.GetWeakPtr(),
                                base::RetainedRef(host)));
}

void BrowserRequestGuard::AttachWorker(content::DevToolsAgentHost* host) {
  if (workers_to_attach_.erase(host->GetId()) &&
      (host->GetBrowserContext() != context_ || !Attach(host))) {
    Fail();
  }
}

void BrowserRequestGuard::DevToolsAgentHostCreated(
    content::DevToolsAgentHost* host) {
  ObserveWorker(host);
}

bool AgentMayAttachToURL(const GURL& url, bool is_webui) {
  if (is_webui) {
    return false;
  }
  if (url.is_empty() || url.IsAboutBlank() || url.SchemeIs(url::kDataScheme)) {
    return true;
  }
  // The PDF viewer's frame, which the navigation throttle lets in: refusing
  // it would detach the session of the page that embeds the file.
  if (url.SchemeIs(extensions::kExtensionScheme) &&
      url.host() == extension_misc::kPdfExtensionId) {
    return true;
  }
  // A blob: URL belongs to the origin that made it.
  const GURL site = url.SchemeIsBlob() ? url::Origin::Create(url).GetURL() : url;
  return site.SchemeIsHTTPOrHTTPS() &&
         !site.DomainIs("chromewebstore.google.com") &&
         !site.DomainIs("chrome.google.com") && site.host() != "jaal";
}

bool BrowserRequestGuard::MayAttachToURL(const GURL& url, bool is_webui) {
  return AgentMayAttachToURL(url, is_webui);
}

bool BrowserRequestGuard::IsTrusted() {
  return false;
}

bool BrowserRequestGuard::MayReadLocalFiles() {
  return false;
}

bool BrowserRequestGuard::MayWriteLocalFiles() {
  return false;
}

void BrowserRequestGuard::AgentHostClosed(content::DevToolsAgentHost* host) {
  if (targets_.erase(host)) {
    Fail();
  }
}

void BrowserRequestGuard::DispatchProtocolMessage(
    content::DevToolsAgentHost* host,
    base::span<const uint8_t> message) {
  auto target = targets_.find(host);
  if (target == targets_.end()) {
    return;
  }
  auto parsed = base::JSONReader::ReadDict(base::as_string_view(message),
                                           base::JSON_PARSE_RFC);
  if (!parsed) {
    Fail();
    return;
  }
  const auto reply_id = parsed->FindInt("id");
  if (reply_id && TraceBrowserFetchForTesting()) {
    LOG(INFO) << "jaal browser fetch reply id=" << *reply_id
              << " ok=" << (parsed->FindDict("result") != nullptr);
  }
  if (reply_id == target->second.enable_id) {
    target->second.ready = parsed->FindDict("result") != nullptr;
    if (!target->second.ready) {
      Fail();
    }
  }
  const auto* method = parsed->FindString("method");
  auto* params = parsed->FindDict("params");
  if (method && *method == "Fetch.requestPaused" && params) {
    if (TraceBrowserFetchForTesting()) {
      const auto* request_id = params->FindString("requestId");
      const auto* resource_type = params->FindString("resourceType");
      const auto* request = params->FindDict("request");
      const auto* request_url = request ? request->FindString("url") : nullptr;
      const auto* http_method = request ? request->FindString("method") : nullptr;
      LOG(INFO) << "jaal browser fetch event method=" << *method
                << " requestId=" << (request_id ? *request_id : "")
                << " resourceType=" << (resource_type ? *resource_type : "")
                << " httpMethod=" << (http_method ? *http_method : "")
                << " origin="
                << (request_url
                        ? url::Origin::Create(GURL(*request_url)).Serialize()
                        : "");
    }
    // The next DevTools command may deliver a reply inline.
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE,
        base::BindOnce(&BrowserRequestGuard::RequestPaused,
                       weak_factory_.GetWeakPtr(), base::RetainedRef(host),
                       service_->RequiresApproval(), std::move(*params)));
  }
}

void BrowserRequestGuard::RequestPaused(content::DevToolsAgentHost* host,
                                        bool controlled,
                                        base::DictValue params) {
  auto target = targets_.find(host);
  const auto* id = params.FindString("requestId");
  if (target == targets_.end() || !id) {
    return;
  }
  if (!target->second.held.emplace(*id).second) {
    return;
  }
  const auto* request = params.FindDict("request");
  const auto* method = request ? request->FindString("method") : nullptr;
  const auto* url_text = request ? request->FindString("url") : nullptr;
  const auto* type = params.FindString("resourceType");
  if (!method || !url_text || !type) {
    Resolve(host, *id, false);
    return;
  }
  const GURL url(*url_text);
  if (!controlled || *method == "GET" || *method == "HEAD" ||
      *method == "OPTIONS" ||
      (*type != "Fetch" && *type != "XHR" && *type != "Other") ||
      !net::SchemefulSite::IsSameSite(url::Origin::Create(url), origin_)) {
    Resolve(host, *id, true);
    return;
  }
  auto bytes = RequestBytes(*request);
  if (bytes && bytes->empty()) {
    Resolve(host, *id, true);
    return;
  }
  std::string_view content_type;
  if (const auto* headers = request->FindDict("headers")) {
    for (const auto entry : *headers) {
      if (base::EqualsCaseInsensitiveASCII(entry.first, "Content-Type") &&
          entry.second.is_string()) {
        content_type = entry.second.GetString();
        break;
      }
    }
  }
  auto summary =
      bytes ? SummarizeApproval(*method, url, origin_, *bytes, content_type)
            : std::nullopt;
  if (summary && host != page_.get()) {
    summary->Set("worker", host->GetURL().spec());
  }
  if (!summary ||
      !service_->HoldApproval(std::move(*summary),
                              base::BindOnce(&BrowserRequestGuard::Resolve,
                                             weak_factory_.GetWeakPtr(),
                                             base::RetainedRef(host), *id))) {
    Resolve(host, *id, false);
  }
}

void BrowserRequestGuard::Resolve(content::DevToolsAgentHost* host,
                                  std::string id,
                                  bool allow) {
  const auto target = targets_.find(host);
  if (target == targets_.end() || !target->second.held.erase(id)) {
    return;
  }
  auto params = base::DictValue().Set("requestId", std::move(id));
  if (!allow) {
    params.Set("errorReason", "BlockedByClient");
  }
  Send(host, ++sequence_, allow ? "Fetch.continueRequest" : "Fetch.failRequest",
       std::move(params));
}

void BrowserRequestGuard::Send(content::DevToolsAgentHost* host,
                               int id,
                               std::string_view method,
                               base::DictValue params) {
  if (TraceBrowserFetchForTesting()) {
    const auto* request_id = params.FindString("requestId");
    LOG(INFO) << "jaal browser fetch send id=" << id << " method=" << method
              << " requestId=" << (request_id ? *request_id : "")
              << " origin=" << origin_.Serialize();
  }
  std::string json;
  if (!base::JSONWriter::Write(base::DictValue()
                                   .Set("id", id)
                                   .Set("method", method)
                                   .Set("params", std::move(params)),
                               &json)) {
    Fail();
    return;
  }
  host->DispatchProtocolMessage(this, base::as_byte_span(json));
}

}  // namespace jaal
