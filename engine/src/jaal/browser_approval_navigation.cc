#include "jaal/browser_approval_navigation.h"

#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <utility>

#include "base/functional/bind.h"
#include "base/json/json_reader.h"
#include "base/memory/weak_ptr.h"
#include "base/strings/escape.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_split.h"
#include "base/strings/string_util.h"
#include "base/values.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/navigation_throttle.h"
#include "content/public/browser/navigation_throttle_registry.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "crypto/hash.h"
#include "extensions/common/constants.h"
#include "jaal/agent_files.h"
#include "jaal/browser_request_guard.h"
#include "jaal/browser_service.h"
#include "net/base/net_errors.h"
#include "net/http/http_request_headers.h"
#include "services/network/public/cpp/data_element.h"
#include "services/network/public/cpp/resource_request_body.h"
#include "url/gurl.h"
#include "url/origin.h"
#include "url/url_constants.h"

namespace jaal {
namespace {

std::optional<std::string> ReadBody(content::NavigationHandle& navigation) {
  auto body = navigation.GetPostData();
  std::string bytes;
  if (!body) {
    return bytes;
  }
  for (const auto& element : *body->elements()) {
    if (element.type() != network::DataElement::Tag::kBytes) {
      return std::nullopt;
    }
    const auto chunk = element.As<network::DataElementBytes>().AsStringView();
    if (chunk.size() > 64 * 1024 - bytes.size()) {
      return std::nullopt;
    }
    bytes.append(chunk);
  }
  return bytes;
}

std::string DecodeField(std::string_view field) {
  std::string decoded = base::UnescapeBinaryURLComponent(
      field, base::UnescapeRule::REPLACE_PLUS_WITH_SPACE);
  return base::IsStringUTF8AllowingNoncharacters(decoded) ? decoded
                                                          : "[binary]";
}

base::ListValue FormFields(std::string_view encoded) {
  base::ListValue fields;
  for (const auto pair : base::SplitStringPiece(
           encoded, "&", base::KEEP_WHITESPACE, base::SPLIT_WANT_NONEMPTY)) {
    const auto separator = pair.find('=');
    const auto value = separator == std::string_view::npos
                           ? std::string_view()
                           : pair.substr(separator + 1);
    fields.Append(base::DictValue()
                      .Set("name", DecodeField(pair.substr(0, separator)))
                      .Set("value", DecodeField(value)));
  }
  return fields;
}

std::optional<base::ListValue> MultipartFields(std::string_view body,
                                               std::string_view content_type) {
  const auto boundary_param = content_type.find("boundary=");
  if (boundary_param == std::string_view::npos) {
    return std::nullopt;
  }
  auto boundary = base::TrimWhitespaceASCII(
      content_type.substr(boundary_param + 9), base::TRIM_ALL);
  if (boundary.size() >= 2 && boundary.front() == '"' &&
      boundary.back() == '"') {
    boundary = boundary.substr(1, boundary.size() - 2);
  }
  if (boundary.empty() || boundary.size() > 70 ||
      boundary.find_first_of("\r\n") != std::string_view::npos) {
    return std::nullopt;
  }
  const std::string delimiter = "--" + std::string(boundary);
  const std::string next_part = "\r\n" + delimiter;
  base::ListValue fields;
  while (body.starts_with(delimiter)) {
    body.remove_prefix(delimiter.size());
    if (body == "--" || body == "--\r\n") {
      return fields;
    }
    if (!body.starts_with("\r\n")) {
      return std::nullopt;
    }
    body.remove_prefix(2);
    const auto header_end = body.find("\r\n\r\n");
    if (header_end == std::string_view::npos) {
      return std::nullopt;
    }
    const auto headers = body.substr(0, header_end);
    const auto name_start = headers.find("; name=\"");
    if (name_start == std::string_view::npos ||
        headers.find("filename=") != std::string_view::npos) {
      return std::nullopt;
    }
    auto name = headers.substr(name_start + 8);
    const auto name_end = name.find('"');
    if (name_end == std::string_view::npos) {
      return std::nullopt;
    }
    name = name.substr(0, name_end);
    body.remove_prefix(header_end + 4);
    const auto boundary_start = body.find(next_part);
    if (boundary_start == std::string_view::npos) {
      return std::nullopt;
    }
    const auto value = body.substr(0, boundary_start);
    if (!base::IsStringUTF8AllowingNoncharacters(name) ||
        !base::IsStringUTF8AllowingNoncharacters(value)) {
      return std::nullopt;
    }
    fields.Append(base::DictValue().Set("name", name).Set("value", value));
    body.remove_prefix(boundary_start + 2);
  }
  return std::nullopt;
}

// The leased page that opened this tab, while the agent still drives the tab
// and the user can be asked through that lease.
BrowserService* OpenerOf(content::WebContents* contents) {
  const auto* popup = AgentPopup::FromWebContents(contents);
  auto* opener = popup && popup->agent_drives() ? popup->opener().get() : nullptr;
  return opener && opener->RequiresApproval() ? opener : nullptr;
}

class BrowserApprovalNavigation : public content::NavigationThrottle {
 public:
  explicit BrowserApprovalNavigation(
      content::NavigationThrottleRegistry& registry)
      : NavigationThrottle(registry) {}

  ThrottleCheckResult WillStartRequest() override;
  ThrottleCheckResult WillRedirectRequest() override;
  const char* GetNameForLogging() override;

 private:
  ThrottleCheckResult HoldRequest() {
    auto& navigation = *navigation_handle();
    auto* contents = navigation.GetWebContents();
    auto* service = BrowserService::FromWebContents(contents);
    const std::string_view method = navigation.IsPost() ? "POST" : "GET";
    const bool own = service && service->RequiresApproval();
    if (!own) {
      // A form can open its answer in a new tab, which has no lease yet. Its
      // write is still the agent's, so the page that opened the tab asks.
      service = OpenerOf(contents);
      if (!service || method == "GET") {
        return PROCEED;
      }
    }
    // Codex's scheme rule: a leased tab's frames load only the web. Frames
    // may also hold data:, blob: and srcdoc documents, and the PDF viewer.
    const GURL& url = navigation.GetURL();
    const bool web =
        url.SchemeIsHTTPOrHTTPS() || url.IsAboutBlank() ||
        (!navigation.IsInMainFrame() &&
         (url.SchemeIs(url::kDataScheme) || url.SchemeIsBlob() ||
          url.IsAboutSrcdoc() ||
          (url.SchemeIs(extensions::kExtensionScheme) &&
           url.host() == extension_misc::kPdfExtensionId)));
    if (!web || (url.SchemeIsHTTPOrHTTPS() && !AgentMayAttachToURL(url, false))) {
      service->NoteBlockedNavigation(url.scheme());
      // Any other error code commits an error page over the page in use, and
      // ends its lease: a mailto: link would cost the agent its page.
      return {CANCEL_AND_IGNORE, net::ERR_ABORTED};
    }
    if (method == "GET") {
      return PROCEED;
    }
    auto body = ReadBody(navigation);
    const auto mime = navigation.GetRequestHeaders().GetHeader("Content-Type");
    auto* page = service->web_contents()->GetPrimaryMainFrame();
    auto request =
        body ? SummarizeApproval(method, navigation.GetURL(),
                                 page->GetLastCommittedOrigin(), *body,
                                 mime.value_or(""))
             : std::nullopt;
    if (!request ||
        !service->HoldApproval(
            std::move(*request),
            base::BindOnce(&BrowserApprovalNavigation::Decide,
                           weak_factory_.GetWeakPtr()),
            own ? page->GetWeakDocumentPtr() : content::WeakDocumentPtr())) {
      service->NoteBlockedNavigation("form");
      return {CANCEL_AND_IGNORE, net::ERR_ABORTED};
    }
    return DEFER;
  }

  void Decide(bool approved) {
    if (approved) {
      Resume();
      return;
    }
    CancelDeferredNavigation({CANCEL_AND_IGNORE, net::ERR_ABORTED});
  }

  base::WeakPtrFactory<BrowserApprovalNavigation> weak_factory_{this};
};

content::NavigationThrottle::ThrottleCheckResult
BrowserApprovalNavigation::WillStartRequest() {
  return HoldRequest();
}

content::NavigationThrottle::ThrottleCheckResult
BrowserApprovalNavigation::WillRedirectRequest() {
  return HoldRequest();
}

const char* BrowserApprovalNavigation::GetNameForLogging() {
  return "JaalBrowserApproval";
}

// "otp" also sits inside ordinary names such as "footprint". It counts at the
// start of a word, at a camelCase hump ("smsOtp") or after "t" ("totpCode").
bool IsSensitiveName(std::string_view label) {
  const std::string name = base::ToLowerASCII(label);
  for (std::string_view part :
       {"password", "passwd", "passcode", "secret", "token", "csrf",
        "verification_code", "one-time-code"}) {
    if (name.find(part) != std::string::npos) {
      return true;
    }
  }
  for (size_t at = name.find("otp"); at != std::string::npos;
       at = name.find("otp", at + 1)) {
    if (at == 0 || !base::IsAsciiAlpha(name[at - 1]) ||
        base::IsAsciiUpper(label[at]) || name[at - 1] == 't') {
      return true;
    }
  }
  return false;
}

}  // namespace

std::optional<base::DictValue> SummarizeApproval(
    std::string_view method,
    const GURL& url,
    const url::Origin& origin,
    std::string_view body,
    std::string_view content_type) {
  if (!url.SchemeIsHTTPOrHTTPS() || url.query().size() > 64 * 1024 ||
      body.size() > 64 * 1024) {
    return std::nullopt;
  }
  base::ListValue fields;
  if (method == "GET" ||
      (!body.empty() &&
       (content_type.empty() ||
        base::StartsWith(content_type, "application/x-www-form-urlencoded",
                         base::CompareCase::INSENSITIVE_ASCII)))) {
    fields = FormFields(method == "GET" ? url.query() : body);
  } else if (!body.empty() &&
             base::StartsWith(content_type, "application/json",
                              base::CompareCase::INSENSITIVE_ASCII)) {
    auto json = base::JSONReader::ReadDict(body, base::JSON_PARSE_RFC);
    if (!json) {
      return std::nullopt;
    }
    for (const auto field : *json) {
      std::string value;
      if (field.second.is_string()) {
        base::TruncateUTF8ToByteSize(field.second.GetString(), 256, &value);
      } else {
        value = "[non-text value]";
      }
      fields.Append(base::DictValue()
                        .Set("name", field.first)
                        .Set("value", std::move(value)));
    }
  } else if (!body.empty() &&
             base::StartsWith(content_type, "multipart/form-data",
                              base::CompareCase::INSENSITIVE_ASCII)) {
    auto parts = MultipartFields(body, content_type);
    if (!parts) {
      return std::nullopt;
    }
    fields = std::move(*parts);
  } else if (!body.empty()) {
    return std::nullopt;
  }
  bool any_sensitive = false;
  for (auto& field : fields) {
    auto& entry = field.GetDict();
    const std::string label = *entry.FindString("name");
    const bool sensitive = IsSensitiveName(label);
    any_sensitive |= sensitive;
    entry.Set("label", label);
    entry.Set("sensitive", sensitive);
    if (sensitive) {
      entry.Set("value", "[redacted]");
    }
  }
  // The card shows the URL. A GET form's values are in its query, and a POST
  // can carry a code there too.
  for (const auto& field : FormFields(url.query())) {
    any_sensitive |= IsSensitiveName(*field.GetDict().FindString("name"));
  }
  GURL shown = url;
  if (any_sensitive) {
    GURL::Replacements clean;
    clean.ClearQuery();
    shown = url.ReplaceComponents(clean);
  }
  return base::DictValue()
      .Set("path", url.path())
      .Set("method", method)
      .Set("url", shown.spec())
      .Set("origin", origin.Serialize())
      .Set("fields", std::move(fields))
      .Set("bodyHash", base::HexEncode(crypto::hash::Sha256(body)));
}

void RegisterBrowserApprovalNavigation(
    content::NavigationThrottleRegistry& registry) {
  auto* contents = registry.GetNavigationHandle().GetWebContents();
  if (auto* service = BrowserService::FromWebContents(contents);
      (service && service->RequiresApproval()) || OpenerOf(contents)) {
    registry.AddThrottle(std::make_unique<BrowserApprovalNavigation>(registry));
  }
}

}  // namespace jaal
