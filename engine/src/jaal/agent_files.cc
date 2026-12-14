#include "jaal/agent_files.h"

#include <deque>
#include <map>
#include <string>
#include <string_view>
#include <utility>

#include "base/byte_size.h"
#include "base/files/file_path.h"
#include "base/no_destructor.h"
#include "base/strings/string_util.h"
#include "base/strings/utf_string_conversions.h"
#include "base/time/time.h"
#include "base/values.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/common/pref_names.h"
#include "components/download/public/common/download_create_info.h"
#include "components/download/public/common/download_interrupt_reasons.h"
#include "components/prefs/pref_service.h"
#include "components/safe_browsing/content/common/file_type_policies.h"
#include "content/public/browser/file_select_listener.h"
#include "content/public/browser/global_routing_id.h"
#include "content/public/browser/navigation_controller.h"
#include "content/public/browser/navigation_handle.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "jaal/browser_service.h"
#include "mojo/public/cpp/bindings/callback_helpers.h"
#include "net/base/filename_util.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "third_party/blink/public/mojom/choosers/file_chooser.mojom.h"
#include "ui/base/page_transition_types.h"
#include "ui/base/text/bytes_formatting.h"
#include "url/gurl.h"
#include "url/origin.h"

namespace jaal {
namespace {

constexpr size_t kMaxDeadFrames = 512;

// Whose a file is, and the lease that can ask about it.
struct Owner {
  bool agent = false;
  base::WeakPtr<BrowserService> service;
};

struct DeadFrames {
  std::map<content::GlobalRenderFrameHostId, base::WeakPtr<BrowserService>>
      owners;
  std::deque<content::GlobalRenderFrameHostId> order;
};

DeadFrames& Dead() {
  static base::NoDestructor<DeadFrames> dead;
  return *dead;
}

Owner OwnerOf(content::WebContents& contents, base::TimeDelta grace) {
  auto* service = BrowserService::FromWebContents(&contents);
  if (service && service->AgentDrives(grace)) {
    return {true, service->AsWeakPtr()};
  }
  const auto* popup = AgentPopup::FromWebContents(&contents);
  if (popup && popup->agent_drives()) {
    return {true, popup->opener()};
  }
  return {};
}

Owner OwnerOfDownload(const download::DownloadCreateInfo& info) {
  const content::GlobalRenderFrameHostId id(info.render_process_id,
                                            info.render_frame_id);
  auto* frame = content::RenderFrameHost::FromID(id);
  if (!frame || !frame->IsActive()) {
    const auto dead = Dead().owners.find(id);
    if (dead != Dead().owners.end()) {
      return {true, dead->second};
    }
  }
  auto* contents = content::WebContents::FromRenderFrameHost(frame);
  if (!contents) {
    return {};
  }
  contents = contents->GetOutermostWebContents();
  const auto* service = BrowserService::FromWebContents(contents);
  if (service && !info.request_initiator && !info.url_chain.empty() &&
      service->UserWentTo(info.url_chain.front())) {
    return {};
  }
  return OwnerOf(*contents, kAgentDownloadGrace);
}

// The name the download would get, as DownloadTargetDeterminer picks it.
// With `from_type` the extension comes from the response's type instead,
// which that class does when it trusts the type more.
base::FilePath FileName(const download::DownloadCreateInfo& info,
                        const std::string& charset,
                        bool from_type) {
  const std::string suggested =
      info.save_info ? base::UTF16ToUTF8(info.save_info->suggested_name)
                     : std::string();
  return from_type
             ? net::GenerateFileName(info.url(), std::string(), charset,
                                     std::string(), info.mime_type, "download",
                                     /*should_replace_extension=*/true)
             : net::GenerateFileName(info.url(), info.content_disposition,
                                     charset, suggested, info.mime_type,
                                     "download");
}

bool IsProgram(const base::FilePath& name, const PrefService* prefs) {
  return safe_browsing::FileTypePolicies::GetInstance()->GetFileDangerLevel(
             name, GURL(), prefs) !=
         safe_browsing::DownloadFileType::NOT_DANGEROUS;
}

// A query can carry a token, and a data: URL is the whole file.
std::string ShownUrl(const GURL& url) {
  if (!url.SchemeIsHTTPOrHTTPS()) {
    return std::string(url.scheme()) + ":";
  }
  GURL::Replacements clean;
  clean.ClearUsername();
  clean.ClearPassword();
  clean.ClearQuery();
  clean.ClearRef();
  return url.ReplaceComponents(clean).spec();
}

// The host that made the file. A blob: or data: URL has none of its own, so
// it's the page's.
std::string SourceHost(const download::DownloadCreateInfo& info) {
  const auto origin = url::Origin::Create(info.url());
  return origin.opaque() && info.request_initiator
             ? info.request_initiator->host()
             : origin.host();
}

base::DictValue Field(std::string_view name, std::string_view value) {
  return base::DictValue()
      .Set("name", name)
      .Set("label", name)
      .Set("value", value)
      .Set("sensitive", false);
}

base::DictValue DescribeDownload(const download::DownloadCreateInfo& info,
                                 const base::FilePath& path) {
  std::string name;
  base::TruncateUTF8ToByteSize(path.AsUTF8Unsafe(), 255, &name);
  const std::string host = SourceHost(info);
  auto fields = base::ListValue().Append(Field("File", name));
  auto file = base::DictValue()
                  .Set("name", name)
                  .Set("type", info.mime_type)
                  .Set("host", host);
  if (info.total_bytes > 0) {
    file.Set("size", static_cast<double>(info.total_bytes));
    fields.Append(Field(
        "Size", base::UTF16ToUTF8(ui::FormatBytes(base::ByteSize(
                    static_cast<uint64_t>(info.total_bytes))))));
  }
  if (!info.mime_type.empty()) {
    fields.Append(Field("Type", info.mime_type));
  }
  fields.Append(Field("From", host));
  return base::DictValue()
      .Set("kind", "download")
      .Set("method", "Download")
      .Set("path", info.url().SchemeIsHTTPOrHTTPS() ? info.url().path()
                                                    : std::string_view())
      .Set("url", ShownUrl(info.url()))
      .Set("origin", info.request_initiator
                         ? info.request_initiator->Serialize()
                         : std::string())
      .Set("fields", std::move(fields))
      .Set("bodyHash", "")
      .Set("file", std::move(file));
}

Owner OwnerOfFrame(content::RenderFrameHost& frame) {
  auto* contents = content::WebContents::FromRenderFrameHost(&frame);
  // The user's own click on a page ends the agent's turn at once, so a file
  // dialog they open has no grace time.
  return contents ? OwnerOf(*contents->GetOutermostWebContents(),
                            base::TimeDelta())
                  : Owner{};
}

base::DictValue DescribeUpload(content::RenderFrameHost& frame,
                               const blink::mojom::FileChooserParams& params) {
  constexpr size_t kMaxTypes = 16;
  constexpr size_t kMaxTypeSize = 100;
  base::ListValue accept;
  std::string accepts;
  for (const auto& type : params.accept_types) {
    std::string clipped;
    base::TruncateUTF8ToByteSize(base::UTF16ToUTF8(type), kMaxTypeSize,
                                 &clipped);
    if (!clipped.empty() && accept.size() < kMaxTypes) {
      accepts += (accepts.empty() ? "" : ", ") + clipped;
      accept.Append(std::move(clipped));
    }
  }
  const bool multiple =
      params.mode == blink::mojom::FileChooserParams::Mode::kOpenMultiple;
  auto fields = base::ListValue().Append(
      Field("Files", multiple ? "One or more" : "One"));
  if (!accepts.empty()) {
    fields.Append(Field("Accepts", accepts));
  }
  const GURL& url = frame.GetLastCommittedURL();
  return base::DictValue()
      .Set("kind", "upload")
      .Set("method", "Upload")
      .Set("path", url.SchemeIsHTTPOrHTTPS() ? url.path() : std::string_view())
      .Set("url", ShownUrl(url))
      .Set("origin", frame.GetLastCommittedOrigin().Serialize())
      .Set("fields", std::move(fields))
      .Set("bodyHash", "")
      .Set("upload", base::DictValue()
                         .Set("multiple", multiple)
                         .Set("accept", std::move(accept)));
}

}  // namespace

WEB_CONTENTS_USER_DATA_KEY_IMPL(AgentPopup);

FileRequest::FileRequest(scoped_refptr<content::FileSelectListener> listener,
                         content::WeakDocumentPtr document,
                         bool multiple)
    : listener_(std::move(listener)),
      document_(std::move(document)),
      multiple_(multiple) {}

FileRequest::~FileRequest() {
  Cancel();
}

bool FileRequest::Supply(const std::vector<base::FilePath>& files) {
  const auto* frame = document_.AsRenderFrameHostIfValid();
  if (!listener_ || !frame || !frame->IsActive()) {
    Cancel();
    return false;
  }
  auto listener = std::move(listener_);
  std::vector<blink::mojom::FileChooserFileInfoPtr> chosen;
  for (const auto& file : files) {
    chosen.push_back(blink::mojom::FileChooserFileInfo::NewNativeFile(
        blink::mojom::NativeFileInfo::New(file, std::u16string(),
                                          std::vector<std::u16string>())));
  }
  using Mode = blink::mojom::FileChooserParams::Mode;
  listener->FileSelected(std::move(chosen), base::FilePath(),
                         multiple_ ? Mode::kOpenMultiple : Mode::kOpen);
  return true;
}

void FileRequest::Cancel() {
  if (auto listener = std::move(listener_)) {
    listener->FileSelectionCanceled();
  }
}

AgentPopup::AgentPopup(content::WebContents* contents,
                       base::WeakPtr<BrowserService> opener,
                       uint64_t epoch,
                       bool agent_drives)
    : content::WebContentsUserData<AgentPopup>(*contents),
      content::WebContentsObserver(contents),
      opener_(std::move(opener)),
      epoch_(epoch),
      agent_drives_(agent_drives) {}

AgentPopup::~AgentPopup() = default;

uint64_t AgentPopup::TakeEpoch() {
  return std::exchange(epoch_, 0);
}

void AgentPopup::DidOpenRequestedURL(content::WebContents* new_contents,
                                     content::RenderFrameHost*,
                                     const GURL&,
                                     const content::Referrer&,
                                     WindowOpenDisposition,
                                     ui::PageTransition,
                                     bool,
                                     bool) {
  // BrowserService marks what a tab with a lease of its own opens.
  const auto* service = BrowserService::FromWebContents(web_contents());
  if (agent_drives_ && new_contents && !(service && service->HasLease()) &&
      !AgentPopup::FromWebContents(new_contents)) {
    AgentPopup::CreateForWebContents(new_contents, opener_, uint64_t{0}, true);
  }
}

void AgentPopup::DidGetUserInteraction(const blink::WebInputEvent& event) {
  if (IsUserInput(event)) {
    agent_drives_ = false;
  }
}

void AgentPopup::DidFinishNavigation(content::NavigationHandle* navigation) {
  if (navigation->HasCommitted() && IsUserNavigation(*navigation) &&
      web_contents()->GetController().GetEntryCount() > 1) {
    agent_drives_ = false;
  }
}

void AgentPopup::RenderFrameDeleted(content::RenderFrameHost* frame) {
  if (agent_drives_) {
    RememberAgentFrame(*frame, opener_);
  }
}

bool IsUserInput(const blink::WebInputEvent& event) {
  using Type = blink::WebInputEvent::Type;
  const auto type = event.GetType();
  return !(event.GetModifiers() & blink::WebInputEvent::kFromDebugger) &&
         (type == Type::kMouseDown || type == Type::kRawKeyDown ||
          type == Type::kKeyDown || type == Type::kTouchStart ||
          type == Type::kGestureTapDown);
}

bool IsUserNavigation(content::NavigationHandle& navigation) {
  // A page's own history.back() looks browser-initiated.
  return navigation.IsInPrimaryMainFrame() && !navigation.IsSameDocument() &&
         !navigation.IsRendererInitiated() &&
         !(navigation.GetPageTransition() & ui::PAGE_TRANSITION_FORWARD_BACK);
}

void RememberAgentFrame(content::RenderFrameHost& frame,
                        base::WeakPtr<BrowserService> owner) {
  auto& dead = Dead();
  const auto id = frame.GetGlobalId();
  if (dead.owners.insert_or_assign(id, std::move(owner)).second) {
    dead.order.push_back(id);
  }
  if (dead.order.size() > kMaxDeadFrames) {
    dead.owners.erase(dead.order.front());
    dead.order.pop_front();
  }
}

void HoldAgentDownload(const download::DownloadCreateInfo& info,
                       base::OnceCallback<void(bool allow)> decide) {
  const Owner owner = OwnerOfDownload(info);
  if (!owner.agent) {
    std::move(decide).Run(true);
    return;
  }
  auto* service = owner.service.get();
  // A response that failed has no file to ask about.
  if (!service || info.result != download::DOWNLOAD_INTERRUPT_REASON_NONE) {
    std::move(decide).Run(false);
    return;
  }
  const PrefService* prefs =
      Profile::FromBrowserContext(service->web_contents()->GetBrowserContext())
          ->GetPrefs();
  const std::string charset = prefs->GetString(prefs::kDefaultCharset);
  const base::FilePath name = FileName(info, charset, /*from_type=*/false);
  auto request = DescribeDownload(info, name);
  if (IsProgram(name, prefs) ||
      IsProgram(FileName(info, charset, /*from_type=*/true), prefs)) {
    std::move(decide).Run(false);
    service->ReportRefused(std::move(request), "program");
    return;
  }
  auto refused = request.Clone();
  if (!service->HoldApproval(
          std::move(request),
          mojo::WrapCallbackWithDefaultInvokeIfNotRun(std::move(decide),
                                                      false))) {
    service->ReportRefused(std::move(refused), "unavailable");
  }
}

bool RunAgentFileChooser(content::RenderFrameHost* frame,
                         scoped_refptr<content::FileSelectListener>& listener,
                         const blink::mojom::FileChooserParams& params) {
  const Owner owner = OwnerOfFrame(*frame);
  if (!owner.agent) {
    return false;
  }
  using Mode = blink::mojom::FileChooserParams::Mode;
  auto files = base::MakeRefCounted<FileRequest>(
      std::move(listener), frame->GetWeakDocumentPtr(),
      params.mode == Mode::kOpenMultiple);
  auto* service = owner.service.get();
  if (!service) {
    files->Cancel();
    return true;
  }
  auto request = DescribeUpload(*frame, params);
  auto refused = request.Clone();
  // A whole folder is more than the user can judge on a card.
  const bool askable =
      params.mode == Mode::kOpen || params.mode == Mode::kOpenMultiple;
  if (!askable || !service->HoldUpload(std::move(request), files)) {
    files->Cancel();
    service->ReportRefused(std::move(refused), "unavailable");
  }
  return true;
}

bool RefuseAgentFilePicker(content::RenderFrameHost* frame) {
  const Owner owner = OwnerOfFrame(*frame);
  if (owner.agent && owner.service) {
    owner.service->ReportRefused(
        DescribeUpload(*frame, blink::mojom::FileChooserParams()),
        "unavailable");
  }
  return owner.agent;
}

}  // namespace jaal
