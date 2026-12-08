#include "jaal/rewind.h"

#include <algorithm>
#include <utility>

#include "base/functional/bind.h"
#include "base/json/json_writer.h"
#include "base/location.h"
#include "base/memory/ref_counted.h"
#include "base/task/bind_post_task.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "base/values.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/common/chrome_isolated_world_ids.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/browser_thread.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/weak_document_ptr.h"
#include "content/public/browser/web_contents.h"
#include "jaal/browser_service.h"
#include "jaal/engine.h"
#include "ui/gfx/codec/webp_codec.h"
#include "url/gurl.h"

namespace jaal {
namespace {

constexpr auto kReadTimeout = base::Seconds(3);

// Run in Chrome's internal isolated world. A document that has received input
// may echo it anywhere, including in a canvas or a custom element.
constexpr char16_t kReadPage[] =
    uR"JS(
(() => {
  const watch = globalThis.jaalRewindWatch ??= (() => {
    const state = {
      id: Array.from(crypto.getRandomValues(new Uint32Array(4))).join('-'),
      revision: 0,
      edited: navigator.userActivation.hasBeenActive
    };
    const exclude = () => { state.edited = true; };
    for (const type of ['beforeinput', 'input', 'paste', 'drop', 'compositionstart'])
      window.addEventListener(type, exclude, true);
    window.addEventListener('keydown', event => {
      if (event.key.length === 1 || event.key === 'Process') exclude();
    }, true);
    state.observer = new MutationObserver(() => ++state.revision);
    state.observer.observe(document, {
      subtree: true, attributes: true, childList: true, characterData: true
    });
    return state;
  })();
  if (!document.body || watch.edited || document.designMode === 'on' ||
      document.querySelector('[contenteditable], iframe, frame, fencedframe, object, embed, canvas, video') ||
      Array.from(document.querySelectorAll('*')).some(e =>
        e.shadowRoot || e.localName.includes('-') || e.hasAttribute('is')))
    return null;
  for (const field of document.querySelectorAll('input, textarea, select')) {
    if (field.type === 'hidden') continue;
    const name = [field.name, field.id, field.autocomplete, field.placeholder,
                  field.getAttribute('aria-label')].join(' ');
    if (field.type === 'password' ||
        /cc-|credit.?card|card.?num|cvc|cvv|expir/i.test(name) ||
        (field instanceof HTMLTextAreaElement && field.value) ||
        (field instanceof HTMLInputElement &&
            !['button', 'submit', 'reset', 'checkbox', 'radio', 'image'].includes(field.type) &&
            field.value))
      return null;
  }
  if (watch.observer.takeRecords().length) ++watch.revision;
  const main = document.querySelector('main, [role=main], article') ?? document.body;
  return { document: watch.id, revision: watch.revision, x: Math.round(scrollX),
           y: Math.round(scrollY), text: main.innerText.slice(0, 20000) };
})()
)JS";

bool Eligible(content::WebContents* contents, content::RenderFrameHost* frame) {
  if (!contents || !frame || frame != contents->GetPrimaryMainFrame() ||
      !frame->IsRenderFrameLive() || frame->IsErrorDocument() ||
      !frame->GetLastCommittedURL().SchemeIsHTTPOrHTTPS() ||
      frame->GetLastCommittedURL().has_username() ||
      frame->GetLastCommittedURL().has_password() ||
      frame->GetLastCommittedOrigin().opaque() ||
      BrowserService::FromWebContents(contents)) {
    return false;
  }
  auto* profile = Profile::FromBrowserContext(contents->GetBrowserContext());
  if (!profile->IsRegularProfile() ||
      profile->GetPath().BaseName().MaybeAsASCII() == "Jaal Agent") {
    return false;
  }
  int frames = 0;
  frame->ForEachRenderFrameHost(
      [&frames](content::RenderFrameHost*) { ++frames; });
  return frames == 1;
}

class Read : public base::RefCounted<Read> {
 public:
  Read(content::RenderFrameHost* frame, uint32_t width, RewindReply reply)
      : document_(frame->GetWeakDocumentPtr()),
        url_(frame->GetLastCommittedURL()),
        width_(width),
        reply_(std::move(reply)) {}

  void Start() {
    auto runner = base::SingleThreadTaskRunner::GetCurrentDefault();
    runner->PostDelayedTask(FROM_HERE, base::BindOnce(&Read::Timeout, this),
                            kReadTimeout);
    Scan(base::BindOnce(&Read::OnRead, this));
  }

 private:
  friend class base::RefCounted<Read>;
  ~Read() = default;

  content::RenderFrameHost* Frame() const {
    auto* frame = document_.AsRenderFrameHostIfValid();
    if (!frame || frame->GetLastCommittedURL() != url_ ||
        !Eligible(content::WebContents::FromRenderFrameHost(frame), frame)) {
      return nullptr;
    }
    return frame;
  }

  void Scan(content::RenderFrameHost::JavaScriptResultCallback callback) {
    auto* frame = Frame();
    if (!frame) {
      Finish(JAAL_ERR_DENIED, {});
      return;
    }
    frame->ExecuteJavaScriptInIsolatedWorld(kReadPage, std::move(callback),
                                            ISOLATED_WORLD_ID_CHROME_INTERNAL);
  }

  void OnRead(base::Value value) {
    auto* frame = Frame();
    const auto* data = value.GetIfDict();
    if (!reply_ || !frame || !data || !data->FindInt("revision")) {
      Finish(JAAL_ERR_DENIED, {});
      return;
    }
    if (!width_) {
      Finish(JAAL_OK, std::move(value));
      return;
    }
    auto* view = frame->GetView();
    if (!view || !view->IsSurfaceAvailableForCopy()) {
      Finish(JAAL_OK, std::move(value));
      return;
    }
    const gfx::Size size = view->GetViewBounds().size();
    if (size.IsEmpty()) {
      Finish(JAAL_OK, std::move(value));
      return;
    }
    const int width = static_cast<int>(width_);
    const int height =
        std::clamp(static_cast<int64_t>(width) * size.height() / size.width(),
                   int64_t{1}, int64_t{2048});
    view->CopyFromSurface(gfx::Rect(), gfx::Size(width, height),
                          base::Seconds(1),
                          base::BindPostTaskToCurrentDefault(base::BindOnce(
                              &Read::OnBitmap, this, std::move(value))));
  }

  void OnBitmap(base::Value original,
                const content::CopyFromSurfaceResult& result) {
    if (!reply_) {
      return;
    }
    if (!result.has_value() || result->bitmap.drawsNothing()) {
      Scan(base::BindOnce(&Read::OnVerified, this, std::move(original),
                          SkBitmap()));
      return;
    }
    Scan(base::BindOnce(&Read::OnVerified, this, std::move(original),
                        result->bitmap));
  }

  void OnVerified(base::Value original, SkBitmap bitmap, base::Value checked) {
    if (!reply_ || !Frame() || checked != original) {
      Finish(JAAL_ERR_DENIED, {});
      return;
    }
    auto webp = bitmap.drawsNothing() ? std::nullopt
                                      : gfx::WebpCodec::Encode(bitmap, 70);
    Finish(JAAL_OK, std::move(original), webp.value_or(std::vector<uint8_t>()));
  }

  void Timeout() { Finish(JAAL_ERR_CANCELLED, {}); }

  void Finish(jaal_status status,
              base::Value value,
              std::vector<uint8_t> webp = {}) {
    if (!reply_) {
      return;
    }
    auto json = status == JAAL_OK ? base::WriteJson(value) : std::nullopt;
    if (status == JAAL_OK && !json) {
      status = JAAL_ERR_INTERNAL;
    }
    auto reply = std::move(reply_);
    std::move(reply).Run(status, json.value_or(std::string()), std::move(webp));
  }

  content::WeakDocumentPtr document_;
  GURL url_;
  uint32_t width_;
  RewindReply reply_;
};

}  // namespace

jaal_status ReadRewindPage(content::WebContents* contents,
                           const char* expected_url,
                           uint32_t width,
                           RewindReply reply) {
  if (!expected_url || (width && width != 480 && width != 640)) {
    return JAAL_ERR_INVALID;
  }
  auto* frame = contents->GetPrimaryMainFrame();
  if (!Eligible(contents, frame) ||
      frame->GetLastCommittedURL() != GURL(expected_url)) {
    return JAAL_ERR_DENIED;
  }
  auto read = base::MakeRefCounted<Read>(frame, width, std::move(reply));
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(&Read::Start, std::move(read)));
  return JAAL_OK;
}

jaal_status Engine::RewindReadPage(jaal_handle handle,
                                   const char* url,
                                   uint32_t width,
                                   jaal_rewind_reply reply,
                                   void* user_data) {
  if (!reply) {
    return JAAL_ERR_INVALID;
  }
  auto* tab = tabs_.Get(handle);
  if (!tab) {
    return JAAL_ERR_GONE;
  }
  return ReadRewindPage(
      tab->GetContents(), url, width,
      base::BindOnce(
          [](jaal_rewind_reply reply, uintptr_t data, jaal_status status,
             std::string json, std::vector<uint8_t> webp) {
            reply(reinterpret_cast<void*>(data), status,
                  status == JAAL_OK ? json.c_str() : nullptr, webp.data(),
                  static_cast<uint32_t>(webp.size()));
          },
          reply, reinterpret_cast<uintptr_t>(user_data)));
}

jaal_status ApiRewindReadPage(jaal_handle tab,
                              const char* url,
                              uint32_t width,
                              jaal_rewind_reply reply,
                              void* user_data) {
  DCHECK_CURRENTLY_ON(content::BrowserThread::UI);
  return Engine::Get().RewindReadPage(tab, url, width, reply, user_data);
}

}  // namespace jaal
