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
#include "base/time/time.h"
#include "content/public/browser/devtools_agent_host.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "extensions/common/constants.h"
#include "jaal/browser_approval_navigation.h"
#include "jaal/browser_service.h"
#include "jaal/fetch_detach_policy.h"
#include "jaal/site_worker_guard.h"
#include "net/base/schemeful_site.h"
#include "url/gurl.h"
#include "url/url_constants.h"

namespace jaal {
namespace {

constexpr size_t kMaxBody = 64 * 1024;
// How long after a page leaves a site its own late writes still need asking.
constexpr auto kLeftSite = base::Seconds(10);
constexpr auto kMoveRetry = base::Milliseconds(20);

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

FetchGuard::FetchGuard(content::BrowserContext* context, url::Origin origin)
    : context_(context), origin_(std::move(origin)) {
  content::SetFailClosedFetchDetach(this, true);
}

FetchGuard::~FetchGuard() {
  content::SetFailClosedFetchDetach(this, false);
}

void FetchGuard::Release() {
  for (auto& [host, target] : targets_) {
    while (!target.held.empty()) {
      Resolve(host, *target.held.begin(), false);
    }
  }
  auto targets = std::move(targets_);
  for (auto& [host, target] : targets) {
    host->DetachClient(this);
  }
}

bool FetchGuard::Attached(content::DevToolsAgentHost* host) const {
  return targets_.contains(host);
}

bool FetchGuard::TargetsReady() const {
  return std::ranges::all_of(
      targets_, [](const auto& entry) { return entry.second.ready; });
}

bool FetchGuard::Attach(content::DevToolsAgentHost* host) {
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

bool FetchGuard::MayAttachToURL(const GURL& url, bool is_webui) {
  return AgentMayAttachToURL(url, is_webui);
}

bool FetchGuard::IsTrusted() {
  return false;
}

bool FetchGuard::MayReadLocalFiles() {
  return false;
}

bool FetchGuard::MayWriteLocalFiles() {
  return false;
}

void FetchGuard::AgentHostClosed(content::DevToolsAgentHost* host) {
  if (targets_.erase(host)) {
    Fail();
  }
}

void FetchGuard::DispatchProtocolMessage(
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
        base::BindOnce(&FetchGuard::RequestPaused,
                       weak_factory_.GetWeakPtr(), base::RetainedRef(host),
                       Controlled(), std::move(*params)));
  }
}

void FetchGuard::RequestPaused(content::DevToolsAgentHost* host,
                                        bool controlled,
                                        base::DictValue params) {
  auto target = targets_.find(host);
  const auto* id = params.FindString("requestId");
  if (target == targets_.end() || !id) {
    return;
  }
  const auto* request = params.FindDict("request");
  const auto* method = request ? request->FindString("method") : nullptr;
  const auto* url_text = request ? request->FindString("url") : nullptr;
  const auto* type = params.FindString("resourceType");
  const GURL url(url_text ? *url_text : std::string());
  const bool writes =
      method && *method != "GET" && *method != "HEAD" && *method != "OPTIONS";
  // A new page's first writes can get here before its commit does.
  if (controlled && writes && MovingTo(url)) {
    base::SingleThreadTaskRunner::GetCurrentDefault()->PostDelayedTask(
        FROM_HERE,
        base::BindOnce(&FetchGuard::RequestPaused, weak_factory_.GetWeakPtr(),
                       base::RetainedRef(host), controlled, std::move(params)),
        kMoveRetry);
    return;
  }
  if (!target->second.held.emplace(*id).second) {
    return;
  }
  if (!method || !url_text || !type) {
    Resolve(host, *id, false);
    return;
  }
  const auto site = SiteOf(url);
  if (!controlled || !writes ||
      (*type != "Fetch" && *type != "XHR" && *type != "Other") || !site) {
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
      bytes ? SummarizeApproval(*method, url, *site, *bytes, content_type)
            : std::nullopt;
  if (!summary || !Ask(host, *id, std::move(*summary))) {
    Resolve(host, *id, false);
  }
}

std::optional<url::Origin> FetchGuard::SiteOf(const GURL& url) const {
  if (net::SchemefulSite::IsSameSite(url::Origin::Create(url), origin_)) {
    return origin_;
  }
  return std::nullopt;
}

bool FetchGuard::MovingTo(const GURL& url) const {
  return false;
}

void FetchGuard::Resolve(content::DevToolsAgentHost* host,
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

void FetchGuard::Send(content::DevToolsAgentHost* host,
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

BrowserRequestGuard::BrowserRequestGuard(BrowserService& service,
                                         content::WebContents& contents,
                                         url::Origin origin)
    : FetchGuard(contents.GetBrowserContext(), std::move(origin)),
      service_(&service),
      page_(content::DevToolsAgentHost::GetOrCreateFor(&contents)) {}

BrowserRequestGuard::~BrowserRequestGuard() {
  if (workers_) {
    workers_.ExtractAsDangling()->Leave(this);
  }
  Release();
}

void BrowserRequestGuard::Start() {
  workers_ = SiteWorkerGuard::Join(this, context_, origin_);
  if (workers_->Failed() || !Attach(page_.get())) {
    Fail();
  }
}

void BrowserRequestGuard::MoveTo(const url::Origin& origin) {
  left_ = std::exchange(origin_, origin);
  left_at_ = base::TimeTicks::Now();
  if (workers_) {
    workers_.ExtractAsDangling()->Leave(this);
  }
  workers_ = SiteWorkerGuard::Join(this, context_, origin_);
  if (workers_->Failed() || !Attached(page_.get())) {
    Fail();
  }
}

std::optional<url::Origin> BrowserRequestGuard::SiteOf(const GURL& url) const {
  if (auto site = FetchGuard::SiteOf(url)) {
    return site;
  }
  if (!left_at_.is_null() && base::TimeTicks::Now() - left_at_ < kLeftSite &&
      net::SchemefulSite::IsSameSite(url::Origin::Create(url), left_)) {
    return left_;
  }
  return std::nullopt;
}

bool BrowserRequestGuard::MovingTo(const GURL& url) const {
  return service_->LeavingFor(url);
}

bool BrowserRequestGuard::Ready() const {
  return !failed_ && Attached(page_.get()) && TargetsReady() && workers_ &&
         workers_->Ready();
}

void BrowserRequestGuard::Fail() {
  failed_ = true;
  service_->GuardFailed();
}

bool BrowserRequestGuard::Controlled() const {
  return service_->RequiresApproval();
}

bool BrowserRequestGuard::Ask(content::DevToolsAgentHost* host,
                              const std::string& id,
                              base::DictValue summary) {
  return service_->HoldApproval(
      std::move(summary),
      base::BindOnce(&BrowserRequestGuard::Resolve, weak_factory_.GetWeakPtr(),
                     base::RetainedRef(host), id),
      service_->web_contents()->GetPrimaryMainFrame()->GetWeakDocumentPtr());
}

}  // namespace jaal
