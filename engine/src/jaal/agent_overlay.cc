#include "jaal/agent_overlay.h"

#include <algorithm>

#include "base/functional/bind.h"
#include "base/scoped_observation.h"
#include "base/strings/string_util.h"
#include "base/strings/utf_string_conversions.h"
#include "base/timer/timer.h"
#include "components/tabs/public/tab_interface.h"
#include "content/public/browser/web_contents.h"
#include "jaal/browser_service.h"
#include "third_party/skia/include/core/SkPathBuilder.h"
#include "ui/compositor/layer.h"
#include "ui/compositor/layer_delegate.h"
#include "ui/compositor/paint_recorder.h"
#include "ui/gfx/animation/animation.h"
#include "ui/gfx/canvas.h"
#include "ui/gfx/font_list.h"
#include "ui/gfx/shadow_value.h"
#include "ui/gfx/skia_paint_util.h"
#if defined(USE_AURA)
#include "ui/aura/window.h"
#include "ui/aura/window_observer.h"
#endif

namespace jaal {

#if defined(USE_AURA)
class JaalAgentOverlay::Painter final : public ui::LayerDelegate,
                                        public aura::WindowObserver {
#else
class JaalAgentOverlay::Painter final : public ui::LayerDelegate {
#endif
 public:
  Painter() {
    layer_->set_delegate(this);
    layer_->SetFillsBoundsOpaquely(false);
    layer_->SetMasksToBounds(true);
  }

  void Style(const jaal_agent_overlay& style) {
    accent_ = style.accent;
    on_accent_ = style.on_accent;
    wait_ = style.wait;
    wait_fill_ = style.wait_fill;
    dark_ = style.dark;
    label_ = base::UTF8ToUTF16(style.label);
    Repaint();
  }

  void Target(jaal_rect rect, bool click, bool waiting) {
    const auto now = base::TimeTicks::Now();
    const auto old_tip = Tip(now);
    const bool first = target_.IsEmpty();
    target_ = gfx::Rect(rect.x, rect.y, rect.width, rect.height);
    waiting_ = waiting;
    reduce_motion_ = !gfx::Animation::ShouldRenderRichAnimation();
    ripple_ = click && !waiting && !reduce_motion_;
    destination_ = gfx::PointF(
        target_.right() - 6,
        click || waiting ? target_.bottom() - 6 : target_.CenterPoint().y());
    start_tip_ = first || reduce_motion_ ? destination_ : old_tip;
    if (first) {
      appearance_time_ = now;
    }
    target_time_ = now;
    animation_.Stop();
    if (!target_.IsEmpty() && (!waiting_ || !reduce_motion_)) {
      animation_.Start(FROM_HERE, base::Milliseconds(16), this,
                       &Painter::Animate);
    }
    Repaint();
  }

  void Update(content::WebContents& contents, bool visible) {
#if defined(USE_AURA)
    auto* page = contents.GetNativeView();
    if (page && visible) {
      auto* parent = page->layer();
      // This is only a compositor layer. Aura hit tests Windows and Views,
      // so the drawing cannot intercept page input in either overlay mode.
      if (page != page_.GetSource()) {
        page_.Reset();
        page_.Observe(page);
      }
      if (layer_->parent() != parent) {
        parent->Add(layer_.get());
      }
      layer_->SetBounds(gfx::Rect(page->bounds().size()));
      parent->StackAtTop(layer_.get());
    }
#endif
    layer_->SetVisible(visible && layer_->parent());
  }

 private:
#if defined(USE_AURA)
  void OnWindowBoundsChanged(aura::Window* window,
                             const gfx::Rect& old_bounds,
                             const gfx::Rect& new_bounds,
                             ui::PropertyChangeReason reason) override {
    layer_->SetBounds(gfx::Rect(new_bounds.size()));
    Repaint();
  }

  void OnWindowDestroying(aura::Window* window) override {
    page_.Reset();
    if (layer_->parent()) {
      layer_->parent()->Remove(layer_.get());
    }
  }
#endif

  gfx::PointF Tip(base::TimeTicks now) const {
    const double elapsed = (now - target_time_).InMillisecondsF();
    double remaining = 1 - std::clamp(elapsed / 200, 0.0, 1.0);
    remaining = remaining * remaining * remaining;
    return gfx::PointF(
        destination_.x() + (start_tip_.x() - destination_.x()) * remaining,
        destination_.y() + (start_tip_.y() - destination_.y()) * remaining);
  }

  void Animate() {
    const auto duration = waiting_         ? base::Milliseconds(200)
                          : reduce_motion_ ? base::Milliseconds(600)
                                           : base::Milliseconds(800);
    if (base::TimeTicks::Now() - target_time_ >= duration) {
      animation_.Stop();
    }
    Repaint();
  }

  void Repaint() { layer_->SchedulePaint(gfx::Rect(layer_->size())); }

  void OnDeviceScaleFactorChanged(float old_scale, float new_scale) override {
    Repaint();
  }

  void OnPaintLayer(const ui::PaintContext& context) override {
    ui::PaintRecorder recorder(context, layer_->size());
    auto* canvas = recorder.canvas();
    // A page can be under control before the first element is targeted.
    // The compositor clips these strokes to the page and never hit-tests them.
    cc::PaintFlags edge;
    edge.setStyle(cc::PaintFlags::kStroke_Style);
    edge.setAntiAlias(true);
    const gfx::Rect bounds(layer_->size());
    for (int width = 32; width >= 4; width -= 4) {
      edge.setStrokeWidth(width);
      edge.setColor(SkColorSetA(accent_, 12 - width / 4));
      canvas->DrawRoundRect(bounds, 10, edge);
    }
    edge.setStrokeWidth(3);
    edge.setColor(SkColorSetA(accent_, 194));
    canvas->DrawRoundRect(bounds, 10, edge);
    if (target_.IsEmpty()) {
      return;
    }
    cc::PaintFlags paint;
    paint.setAntiAlias(true);
    const auto now = base::TimeTicks::Now();
    const double elapsed = (now - target_time_).InMillisecondsF();
    const double fade = waiting_ ? 1
                        : reduce_motion_
                            ? (elapsed < 600 ? 1 : 0)
                            : 1 - std::clamp((elapsed - 600) / 200, 0.0, 1.0);
    if (fade > 0) {
      gfx::Rect ring = target_;
      ring.Outset(3);
      paint.setStyle(cc::PaintFlags::kStroke_Style);
      paint.setStrokeWidth(7);
      paint.setColor(waiting_ ? wait_fill_ : SkColorSetA(accent_, 56 * fade));
      canvas->DrawRoundRect(ring, 8, paint);
      paint.setStrokeWidth(2);
      paint.setColor(waiting_ ? wait_ : SkColorSetA(accent_, 255 * fade));
      canvas->DrawRoundRect(ring, 8, paint);
    }
    const auto tip = Tip(now);
    const int x =
        std::clamp(static_cast<int>(tip.x()), 0, layer_->size().width());
    const int y =
        std::clamp(static_cast<int>(tip.y()), 0, layer_->size().height());
    if (ripple_ && elapsed < 500) {
      const double progress = elapsed / 500;
      paint.setStyle(cc::PaintFlags::kStroke_Style);
      paint.setStrokeWidth(1.5);
      paint.setColor(SkColorSetA(accent_, 204 * (1 - progress)));
      canvas->DrawCircle(gfx::Point(x, y), 13 * (0.3 + 1.2 * progress), paint);
    }
    const float appearance =
        reduce_motion_
            ? 1.0f
            : std::clamp((now - appearance_time_).InMillisecondsF() / 120, 0.0,
                         1.0);
    const float scale = 0.8f + 0.2f * appearance;
    const auto alpha = static_cast<uint8_t>(255 * appearance);
    const auto with_alpha = [alpha](SkColor color) {
      return SkColorSetA(color, alpha * SkColorGetA(color) / 255);
    };
    SkPathBuilder arrow;
    arrow.moveTo(x, y)
        .lineTo(x + 12.5f * scale, y + 6.7f * scale)
        .lineTo(x + 6.9f * scale, y + 8.3f * scale)
        .lineTo(x + 4.3f * scale, y + 13.5f * scale)
        .close();
    const auto path = arrow.detach();
    paint.setStyle(cc::PaintFlags::kFill_Style);
    paint.setColor(with_alpha(accent_));
    paint.setLooper(gfx::CreateShadowDrawLooper({gfx::ShadowValue(
        gfx::Vector2d(0, 1), 2, with_alpha(SkColorSetA(SK_ColorBLACK, 89)))}));
    canvas->DrawPath(path, paint);
    paint.setLooper(nullptr);
    paint.setStyle(cc::PaintFlags::kStroke_Style);
    paint.setColor(with_alpha(SK_ColorWHITE));
    paint.setStrokeWidth(1.4);
    paint.setStrokeJoin(cc::PaintFlags::kRound_Join);
    canvas->DrawPath(path, paint);

    gfx::FontList font("Segoe UI, 12px");
    const int width = font.GetExpectedTextWidth(label_.size()) + 16;
    const int right = std::max(0, layer_->size().width() - width);
    const int bottom = std::max(0, layer_->size().height() - 20);
    gfx::Rect label(std::min(x + 13, right), std::min(y + 12, bottom), width,
                    20);
    paint.setStyle(cc::PaintFlags::kStroke_Style);
    paint.setStrokeWidth(1.5);
    paint.setColor(with_alpha(dark_ ? SkColorSetA(SK_ColorBLACK, 140)
                                    : SkColorSetA(SK_ColorWHITE, 230)));
    canvas->DrawRoundRect(label, 10, paint);
    paint.setStyle(cc::PaintFlags::kFill_Style);
    paint.setColor(with_alpha(accent_));
    canvas->DrawRoundRect(label, 10, paint);
    canvas->DrawStringRectWithFlags(label_, font, with_alpha(on_accent_), label,
                                    gfx::Canvas::TEXT_ALIGN_CENTER);
  }

  std::unique_ptr<ui::Layer> layer_ = ui::Layer::Create(ui::LAYER_TEXTURED);
#if defined(USE_AURA)
  base::ScopedObservation<aura::Window, aura::WindowObserver> page_{this};
#endif
  gfx::Rect target_;
  std::u16string label_;
  SkColor accent_ = 0;
  SkColor on_accent_ = 0;
  SkColor wait_ = 0;
  SkColor wait_fill_ = 0;
  bool dark_ = false;
  bool waiting_ = false;
  bool reduce_motion_ = false;
  bool ripple_ = false;
  gfx::PointF start_tip_;
  gfx::PointF destination_;
  base::TimeTicks target_time_;
  base::TimeTicks appearance_time_;
  base::RepeatingTimer animation_;
};

JaalAgentOverlay::JaalAgentOverlay() : painter_(std::make_unique<Painter>()) {}
JaalAgentOverlay::~JaalAgentOverlay() = default;

void JaalAgentOverlay::Style(const jaal_agent_overlay& style) {
  painter_->Style(style);
}

void JaalAgentOverlay::Target(jaal_rect rect, bool click, bool waiting) {
  painter_->Target(rect, click, waiting);
}

void JaalAgentOverlay::Update(content::WebContents& contents, bool visible) {
  painter_->Update(contents, visible);
}

jaal_status BrowserService::SetOverlay(uint64_t epoch,
                                       const jaal_agent_overlay* style) {
  if (!epoch_ || epoch != epoch_) {
    return JAAL_ERR_GONE;
  }
  if (!style) {
    overlay_enabled_ = false;
    UpdateOverlay();
    return JAAL_OK;
  }
  if (style->struct_size < sizeof(*style) || !style->label ||
      std::string_view(style->label).size() > 24 ||
      !base::IsStringUTF8(style->label)) {
    return JAAL_ERR_INVALID;
  }
#if !defined(USE_AURA)
  return JAAL_ERR_UNSUPPORTED;
#else
  if (!overlay_) {
    overlay_ = std::make_unique<JaalAgentOverlay>();
  }
  overlay_enabled_ = true;
  overlay_->Style(*style);
  UpdateOverlay();
  return JAAL_OK;
#endif
}

void BrowserService::UpdateOverlay() {
  if (overlay_) {
    const auto* tab = tabs::TabInterface::MaybeGetFromContents(web_contents());
    overlay_->Update(*web_contents(), overlay_enabled_ && !paused_ && tab &&
                                          tab->IsActivated() &&
                                          !tab->IsBlocked() &&
                                          web_contents()->GetVisibility() ==
                                              content::Visibility::VISIBLE);
  }
}

void BrowserService::OnVisibilityChanged(content::Visibility visibility) {
  if (capturing_ && visibility != content::Visibility::VISIBLE) {
    Finish(JAAL_ERR_CANCELLED);
  }
  UpdateOverlay();
}

}  // namespace jaal
