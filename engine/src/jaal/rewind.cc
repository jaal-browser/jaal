#include "jaal/rewind.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <limits>
#include <utility>

#include "base/functional/bind.h"
#include "base/json/json_writer.h"
#include "base/location.h"
#include "base/memory/ref_counted.h"
#include "base/scoped_observation.h"
#include "base/task/bind_post_task.h"
#include "base/task/single_thread_task_runner.h"
#include "base/time/time.h"
#include "base/values.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/common/chrome_isolated_world_ids.h"
#include "components/tabs/public/tab_interface.h"
#include "components/viz/common/frame_sinks/copy_output_result.h"
#include "content/public/browser/browser_thread.h"
#include "content/public/browser/document_user_data.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/render_widget_host.h"
#include "content/public/browser/render_widget_host_observer.h"
#include "content/public/browser/render_widget_host_view.h"
#include "content/public/browser/weak_document_ptr.h"
#include "content/public/browser/web_contents.h"
#include "jaal/browser_service.h"
#include "jaal/engine.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "third_party/skia/include/core/SkCanvas.h"
#include "third_party/skia/include/core/SkPaint.h"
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
  const fields = document.querySelectorAll('input, textarea, select');
  const masks = [];
  const viewport = visualViewport;
  for (const field of fields) {
    if (field.type === 'hidden') continue;
    const name = [field.name, field.id, field.autocomplete, field.placeholder,
                  field.getAttribute('aria-label'),
                  ...Array.from(field.labels ?? [], label => label.textContent)].join(' ');
    if (field.type === 'password' ||
        /cc-|credit.?card|card.?num|cvc|cvv|expir/i.test(name) ||
        (field instanceof HTMLTextAreaElement && field.value) ||
        (field instanceof HTMLInputElement &&
            !['button', 'submit', 'reset', 'checkbox', 'radio', 'image'].includes(field.type) &&
            field.value))
      return null;
    if (viewport && viewport.scale === 1) {
      const r = field.getBoundingClientRect();
      const x = value => Math.max(0, Math.min(1, (value - viewport.offsetLeft) / viewport.width));
      const y = value => Math.max(0, Math.min(1, (value - viewport.offsetTop) / viewport.height));
      if (r.width > 0 && r.height > 0) masks.push([x(r.left), y(r.top), x(r.right), y(r.bottom)]);
    }
  }
  if (watch.observer.takeRecords().length) ++watch.revision;
  const main = document.querySelector('main, [role=main], article') ?? document.body;
  return { document: watch.id, revision: watch.revision, x: Math.round(scrollX),
           y: Math.round(scrollY), text: main.innerText.slice(0, 20000),
           masks: viewport?.scale === 1 && masks.length <= 128 ? masks : null };
})()
)JS";

class DocumentInput : public content::DocumentUserData<DocumentInput>,
                      public content::RenderWidgetHost::InputEventObserver,
                      public content::RenderWidgetHostObserver {
 public:
  bool allows_read() const { return widget_.IsObserving() && !edited_; }

 private:
  friend class content::DocumentUserData<DocumentInput>;
  DOCUMENT_USER_DATA_KEY_DECL();

  explicit DocumentInput(content::RenderFrameHost* frame)
      : content::DocumentUserData<DocumentInput>(frame) {
    if (auto* host = frame->GetRenderWidgetHost()) {
      widget_.Observe(host);
      input_.Observe(host);
    }
  }

  void OnInputEvent(const content::RenderWidgetHost&,
                    const blink::WebInputEvent& event,
                    InputEventSource) override {
    edited_ |= blink::WebInputEvent::IsKeyboardEventType(event.GetType());
  }

  void RenderWidgetHostDestroyed(content::RenderWidgetHost*) override {
    input_.Reset();
    widget_.Reset();
  }

  bool edited_ = false;
  base::ScopedObservation<content::RenderWidgetHost,
                          content::RenderWidgetHostObserver>
      widget_{this};
  base::ScopedObservation<content::RenderWidgetHost,
                          content::RenderWidgetHost::InputEventObserver>
      input_{this};
};

DOCUMENT_USER_DATA_KEY_IMPL(DocumentInput);

std::optional<std::vector<uint8_t>> EncodeCapture(
    const SkBitmap& bitmap,
    const base::ListValue* masks) {
  if (bitmap.drawsNothing() || !masks) {
    return std::nullopt;
  }
  if (masks->empty()) {
    return gfx::WebpCodec::Encode(bitmap, 70);
  }
  SkBitmap covered;
  if (!covered.tryAllocPixels(bitmap.info()) ||
      !bitmap.readPixels(covered.pixmap())) {
    return std::nullopt;
  }
  SkCanvas canvas(covered);
  SkPaint paint;
  paint.setColor(SK_ColorBLACK);
  for (const auto& entry : *masks) {
    const auto* rect = entry.GetIfList();
    if (!rect || rect->size() != 4) {
      return std::nullopt;
    }
    std::array<int, 4> pixels;
    for (size_t edge = 0; edge < pixels.size(); ++edge) {
      const auto value = (*rect)[edge].GetIfDouble();
      if (!value || !std::isfinite(*value) || *value < 0 || *value > 1) {
        return std::nullopt;
      }
      const double offset =
          *value * (edge % 2 ? covered.height() : covered.width());
      pixels[edge] =
          static_cast<int>(edge < 2 ? std::floor(offset) : std::ceil(offset));
    }
    canvas.drawIRect(
        SkIRect::MakeLTRB(pixels[0], pixels[1], pixels[2], pixels[3]), paint);
  }
  return gfx::WebpCodec::Encode(covered, 70);
}

bool Eligible(content::WebContents* contents, content::RenderFrameHost* frame) {
  if (!contents || !frame || frame != contents->GetPrimaryMainFrame() ||
      !frame->IsRenderFrameLive() || frame->IsErrorDocument() ||
      !frame->GetLastCommittedURL().SchemeIsHTTPOrHTTPS() ||
      frame->GetLastCommittedURL().has_username() ||
      frame->GetLastCommittedURL().has_password() ||
      frame->GetLastCommittedOrigin().opaque()) {
    return false;
  }
  const auto* service = BrowserService::FromWebContents(contents);
  if (service && service->HasLease()) {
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
  Read(content::RenderFrameHost* frame,
       uint32_t width,
       jaal_handle opener,
       RewindReply reply)
      : document_(frame->GetWeakDocumentPtr()),
        url_(frame->GetLastCommittedURL()),
        width_(width),
        opener_(opener),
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
        !Eligible(content::WebContents::FromRenderFrameHost(frame), frame) ||
        !DocumentInput::GetOrCreateForCurrentDocument(frame)->allows_read()) {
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
    if (!width_ || !data->FindList("masks")) {
      Finish(JAAL_OK, std::move(value));
      return;
    }
    frame->InsertVisualStateCallback(
        base::BindOnce(&Read::CopySurface, this, std::move(value)));
  }

  void CopySurface(base::Value value, bool submitted) {
    auto* frame = Frame();
    if (!reply_ || !frame || !submitted) {
      Finish(JAAL_ERR_DENIED, {});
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
    auto webp = EncodeCapture(bitmap, original.GetDict().FindList("masks"));
    Finish(JAAL_OK, std::move(original), webp.value_or(std::vector<uint8_t>()));
  }

  void Timeout() { Finish(JAAL_ERR_CANCELLED, {}); }

  void Finish(jaal_status status,
              base::Value value,
              std::vector<uint8_t> webp = {}) {
    if (!reply_) {
      return;
    }
    if (status == JAAL_OK) {
      value.GetDict().Remove("masks");
      if (opener_.slot && opener_.slot <= std::numeric_limits<int>::max() &&
          opener_.generation <= std::numeric_limits<int>::max()) {
        value.GetDict().Set("opener",
                            base::ListValue()
                                .Append(static_cast<int>(opener_.slot))
                                .Append(static_cast<int>(opener_.generation)));
      }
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
  jaal_handle opener_;
  RewindReply reply_;
};

}  // namespace

jaal_status ReadRewindPage(content::WebContents* contents,
                           const char* expected_url,
                           uint32_t width,
                           jaal_handle opener,
                           RewindReply reply) {
  if (!expected_url || (width && width != 480 && width != 640 && width != 960)) {
    return JAAL_ERR_INVALID;
  }
  auto* frame = contents->GetPrimaryMainFrame();
  if (!Eligible(contents, frame) ||
      frame->GetLastCommittedURL() != GURL(expected_url)) {
    return JAAL_ERR_DENIED;
  }
  auto read =
      base::MakeRefCounted<Read>(frame, width, opener, std::move(reply));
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
  auto* contents = tab->GetContents();
  auto* opener = contents->GetOpener();
  auto* opener_tab =
      opener ? tabs::TabInterface::MaybeGetFromContents(
                   content::WebContents::FromRenderFrameHost(opener))
             : nullptr;
  const auto opener_handle =
      opener_tab ? tabs_.Find(opener_tab).value_or(jaal_handle{})
                 : jaal_handle{};
  return ReadRewindPage(
      contents, url, width, opener_handle,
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
