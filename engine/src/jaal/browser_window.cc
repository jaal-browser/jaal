#include "jaal/browser_window.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <utility>
#include "base/auto_reset.h"
#include "base/check.h"
#include "base/command_line.h"
#include "base/containers/adapters.h"
#include "base/containers/span.h"
#include "base/functional/bind.h"
#include "base/task/single_thread_task_runner.h"
#include "base/memory/weak_ptr.h"
#include "base/no_destructor.h"
#include "base/notimplemented.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/sequenced_task_runner.h"
#include "build/build_config.h"
#include "chrome/browser/extensions/extension_keybinding_registry.h"
#include "chrome/browser/profiles/profile.h"
#include "components/download/public/common/download_item.h"
#include "content/public/browser/download_manager.h"
#include "chrome/browser/themes/theme_service.h"
#include "chrome/browser/ui/browser_active_state_manager/browser_active_state_manager.h"
#include "chrome/browser/ui/browser_init_state.h"
#include "chrome/browser/ui/browser_window/public/browser_window_features.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/browser/ui/browser_window_state.h"
#include "chrome/browser/ui/exclusive_access/exclusive_access_manager.h"
#include "chrome/browser/ui/exclusive_access/fullscreen_controller.h"
#include "chrome/browser/ui/find_bar/find_bar.h"
#include "chrome/browser/ui/fullscreen/browser_window_fullscreen_controller.h"
#include "chrome/browser/ui/tabs/tab_strip_model.h"
#include "chrome/browser/ui/webui_browser/browser_elements_webui_browser.h"
#include "chrome/browser/ui/window_metadata/window_metadata_controller.h"
#include "components/input/native_web_keyboard_event.h"
#include "content/public/browser/keyboard_event_processing_result.h"
#include "content/public/common/drop_data.h"
#include "content/public/browser/web_contents.h"
#include "jaal/engine.h"
#include "chrome/browser/ui/views/autofill/autofill_bubble_handler_impl.h"
#include "jaal/location_bar.h"
#include "jaal/toolbar_button_provider.h"
#include "ui/content_accelerators/accelerator_util.h"
#include "jaal/modal_dialog_host.h"
#include "third_party/blink/public/common/input/web_input_event.h"
#include "third_party/skia/include/core/SkColor.h"
#include "ui/base/ime/input_method.h"
#include "ui/base/mojom/window_show_state.mojom.h"
#include "ui/compositor/compositor.h"
#include "ui/compositor/layer.h"
#include "ui/display/types/display_constants.h"
#include "ui/events/event.h"
#include "ui/events/keycodes/keyboard_codes.h"
#include "ui/events/types/event_type.h"
#include "ui/gfx/geometry/rect_conversions.h"
#include "ui/gfx/geometry/rounded_corners_f.h"
#include "ui/gfx/geometry/rrect_f.h"
#include "ui/gfx/geometry/size_f.h"
#include "cc/paint/paint_flags.h"
#include "ui/gfx/canvas.h"
#include "ui/gfx/geometry/point.h"
#include "ui/gfx/geometry/rect_f.h"
#include "ui/gfx/geometry/vector2d.h"
#include "ui/gfx/native_ui_types.h"
#include "ui/gfx/shadow_value.h"
#include "ui/gfx/skia_paint_util.h"
#include "third_party/skia/include/core/SkBitmap.h"
#include "third_party/skia/include/effects/SkGradient.h"
#include "third_party/skia/include/core/SkBlendMode.h"
#include "third_party/skia/include/core/SkImage.h"
#include "third_party/skia/include/core/SkM44.h"
#include "third_party/skia/include/core/SkTileMode.h"
#include "cc/paint/paint_image.h"
#include "cc/paint/paint_image_builder.h"
#include "cc/paint/paint_shader.h"
#include "chrome/browser/extensions/extension_view_host.h"
#include "chrome/browser/ui/views/extensions/extension_popup.h"
#include "ui/views/bubble/bubble_anchor.h"
#include "ui/views/bubble/bubble_border.h"
#include "ui/views/controls/native/native_view_host.h"
#include "ui/native_theme/native_theme.h"
#include "ui/views/background.h"
#include "ui/views/controls/webview/webview.h"
#include "ui/views/view.h"
#include "ui/views/widget/widget_delegate.h"

#if BUILDFLAG(IS_WIN)
#include <windows.h>

#include <dwmapi.h>

#include "base/logging.h"
#include "base/memory/raw_ptr_exclusion.h"
#include "base/win/windows_version.h"
#include "ui/aura/window.h"
#include "ui/views/win/hwnd_util.h"
#endif

namespace jaal {

namespace {

const char kJaalBrowserWindowKey[] = "__JAAL_BROWSER_WINDOW__";
#if BUILDFLAG(IS_WIN)
// Synchronous, geometry-only message handled by the shared GPUI child.
constexpr UINT kOverlayWheelHit = WM_APP + 0x4a;

bool SetGlassAccent(HWND hwnd, bool glass, bool dark) {
  // The accent policy keeps the desktop blur when an owned window is inactive.
  // Windows does not expose this attribute in the SDK.
  struct AccentPolicy {
    int state;
    DWORD flags;
    DWORD gradient_color;
    DWORD animation;
  };
  struct CompositionData {
    int attribute;
    // This layout is passed across the user32 ABI and borrows a local policy.
    RAW_PTR_EXCLUSION void* data;
    SIZE_T size;
  };
  using SetCompositionAttribute = BOOL(WINAPI*)(HWND, CompositionData*);
  static const auto set_attribute = reinterpret_cast<SetCompositionAttribute>(
      ::GetProcAddress(::GetModuleHandleW(L"user32.dll"),
                       "SetWindowCompositionAttribute"));
  const int build = base::win::OSInfo::GetInstance()->version_number().build;
  if (build < 17763 || !set_attribute) {
    return false;
  }
  constexpr int kAccentPolicy = 19;
  constexpr int kDisabled = 0;
  constexpr int kBlurBehind = 3;
  constexpr int kAcrylicBlurBehind = 4;
  const int blur_state = build >= 22000 ? kAcrylicBlurBehind : kBlurBehind;
  AccentPolicy policy{glass ? blur_state : kDisabled, 0,
                      glass ? (dark ? 0x6B000000u : 0x73FFFFFFu) : 0u, 0};
  CompositionData data{kAccentPolicy, &policy, sizeof(policy)};
  return set_attribute(hwnd, &data) != FALSE;
}
#endif

// One axis of a jaal_placement: `start` and `end` are distances from the two
// edges, `size` a length, any of them JAAL_AUTO. See jaal_engine.h.
void ResolveAxis(int start, int end, int size, int extent, int* out_start,
                 int* out_size) {
  const bool has_start = start != JAAL_AUTO;
  const bool has_end = end != JAAL_AUTO;
  const bool has_size = size != JAAL_AUTO;
  if (has_start && has_end) {
    const int room = extent - start - end;
    *out_size = has_size ? size : room;
    *out_start = has_size ? start + (room - size) / 2 : start;
  } else if (has_start) {
    *out_size = has_size ? size : extent - start;
    *out_start = start;
  } else if (has_end) {
    *out_size = has_size ? size : extent - end;
    *out_start = extent - end - *out_size;
  } else {
    *out_size = has_size ? size : extent;
    *out_start = (extent - *out_size) / 2;
  }
  *out_size = std::max(0, *out_size);
}

gfx::Rect ResolvePlacement(const jaal_placement& placement,
                           const gfx::Rect& client) {
  int x, y, width, height;
  ResolveAxis(placement.left, placement.right, placement.width, client.width(),
              &x, &width);
  ResolveAxis(placement.top, placement.bottom, placement.height,
              client.height(), &y, &height);
  return gfx::Rect(client.x() + x, client.y() + y, width, height);
}

// Repeat one fixed field of stars so the galaxy looks the same on every launch.
constexpr float kStarFieldWidth = 520.f;
constexpr float kStarFieldHeight = 700.f;

void PaintStars(gfx::Canvas* canvas, const gfx::Rect& bounds, uint32_t count) {
  static constexpr std::array<float, 5> kRadii = {0.5f, 0.6f, 0.7f, 0.9f,
                                                  1.1f};
  static constexpr std::array<SkColor, 4> kColors = {
      SK_ColorWHITE, SK_ColorWHITE, SkColorSetRGB(0xdf, 0xe7, 0xff),
      SkColorSetRGB(0xff, 0xe9, 0xc7)};
  static constexpr std::array<float, 4> kAlphas = {0.35f, 0.5f, 0.7f, 0.9f};
  cc::PaintFlags flags;
  flags.setAntiAlias(true);
  for (float tile_y = 0; tile_y < bounds.height(); tile_y += kStarFieldHeight) {
    for (float tile_x = 0; tile_x < bounds.width();
         tile_x += kStarFieldWidth) {
      // The design's Park-Miller generator, seeded with 7.
      uint64_t seed = 7;
      auto next = [&seed] {
        seed = (seed * 16807) % 2147483647;
        return static_cast<float>(seed) / 2147483647.f;
      };
      for (uint32_t i = 0; i < count; ++i) {
        const float x = next() * kStarFieldWidth;
        const float y = next() * kStarFieldHeight;
        const float radius = kRadii[static_cast<int>(next() * 5) % 5];
        const SkColor color = kColors[static_cast<int>(next() * 4) % 4];
        const float alpha = kAlphas[static_cast<int>(next() * 4) % 4];
        flags.setColor(SkColorSetA(color, static_cast<U8CPU>(alpha * 255)));
        canvas->DrawCircle(gfx::PointF(tile_x + x, tile_y + y), radius, flags);
      }
    }
  }
}

// Grey noise, 180 DIPs square, made once and repeated: the paint's film
// grain.
const cc::PaintImage& GrainTile() {
  static const base::NoDestructor<cc::PaintImage> tile([] {
    constexpr int kSize = 180;
    SkBitmap bitmap;
    bitmap.allocN32Pixels(kSize, kSize);
    uint32_t seed = 11;
    for (int y = 0; y < kSize; ++y) {
      for (int x = 0; x < kSize; ++x) {
        seed = seed * 1664525u + 1013904223u;
        const U8CPU grey = static_cast<U8CPU>(seed >> 24);
        bitmap.eraseArea(SkIRect::MakeXYWH(x, y, 1, 1),
                         SkColorSetARGB(255, grey, grey, grey));
      }
    }
    bitmap.setImmutable();
    return cc::PaintImageBuilder::WithDefault()
        .set_id(cc::PaintImage::GetNextId())
        .set_image(SkImages::RasterFromBitmap(bitmap),
                   cc::PaintImage::GetNextContentId())
        .TakePaintImage();
  }());
  return *tile;
}

void PaintLayer(gfx::Canvas* canvas,
                const gfx::Rect& bounds,
                const jaal_paint_layer& layer) {
  cc::PaintFlags flags;
  flags.setAntiAlias(true);
  if (layer.kind == JAAL_PAINT_RADIAL) {
    // A unit circle's gradient, stretched into the ellipse.
    const SkColor4f colors[] = {SkColor4f::FromColor(layer.from),
                                SkColor4f::FromColor(layer.to)};
    const float stop = std::clamp(layer.to_at, 0.01f, 1.f);
    const SkScalar positions[] = {0.f, stop};
    SkMatrix matrix;
    matrix.setScale(std::max(layer.radius_x * bounds.width(), 1.f),
                    std::max(layer.radius_y * bounds.height(), 1.f));
    matrix.postTranslate(layer.center_x * bounds.width(),
                         layer.center_y * bounds.height());
    flags.setShader(cc::PaintShader::MakeRadialGradient(
        SkPoint::Make(0, 0), 1.f, colors, positions, 2, SkTileMode::kClamp,
        SkGradient::Interpolation(), /*flags=*/0, &matrix));
  } else {
    // CSS's angle: 0 runs up, 90 right. The line runs through the center,
    // long enough that the corners get the end colors.
    const float radians = layer.angle * 3.14159265f / 180.f;
    const float dx = std::sin(radians);
    const float dy = -std::cos(radians);
    const float half = (std::abs(bounds.width() * dx) +
                        std::abs(bounds.height() * dy)) /
                       2.f;
    const gfx::PointF center = gfx::RectF(bounds).CenterPoint();
    const SkPoint points[] = {
        SkPoint::Make(center.x() - dx * half, center.y() - dy * half),
        SkPoint::Make(center.x() + dx * half, center.y() + dy * half)};
    const SkColor4f colors[] = {SkColor4f::FromColor(layer.from),
                                SkColor4f::FromColor(layer.to)};
    flags.setShader(cc::PaintShader::MakeLinearGradient(
        points, colors, nullptr, 2, SkTileMode::kClamp));
  }
  canvas->DrawRect(bounds, flags);
}

}  // namespace

// The widget's contents: the page, the app's own native views above it (the
// sidebar, the command bar), and a blur layer under each see-through one.
//
// The app's views are child HWNDs. GPUI draws through DirectComposition, and
// a child HWND's DirectComposition surface shows above Chrome's own
// compositor window with per-pixel alpha (docs/engine.md › Windows overlays).
class PageAreaView : public views::View {
 public:
  explicit PageAreaView(Profile* profile) {
    web_view_ = AddChildView(std::make_unique<views::WebView>(profile));
  }

  views::WebView* web_view() { return web_view_; }

  void SetPageRect(std::optional<gfx::Rect> rect) {
    page_rect_ = rect;
    page_placement_.reset();
    InvalidateLayout();
  }

  void SetPagePlacement(const jaal_placement& placement) {
    page_placement_ = placement;
    InvalidateLayout();
  }

  void SetPaint(const jaal_window_paint& paint) {
    paint_ = paint;
    SchedulePaint();
  }

  void SetStyle(const jaal_window_style& style) {
    style_ = style;
    web_view_->holder()->SetNativeViewCornerRadii(
        gfx::RoundedCornersF(style.page_corner_radius));
    SchedulePaint();
  }

  bool HasAttached(gfx::AcceleratedWidget native_view) const {
    return FindAttached(native_view) != attached_.end();
  }

  void Attach(gfx::AcceleratedWidget native_view,
              const jaal_view_options& options,
              bool overlay,
              std::optional<bool> popup_passive) {
    Attached view;
    view.native_view = native_view;
    view.needs_parent = true;
    view.overlay = overlay;
    view.popup_passive = popup_passive;
    attached_.push_back(std::move(view));
    Update(native_view, options);
  }

  bool HasOverlay() const {
    return std::ranges::any_of(attached_, &Attached::overlay);
  }

  void SetOverlayBlurs(uint32_t width,
                       uint32_t height,
                       float scale,
                       base::span<const jaal_overlay_blur> blurs) {
    overlay_size_ = gfx::Size(width, height);
    overlay_scale_ = scale;
    overlay_blurs_.assign(blurs.begin(), blurs.end());
    LayoutOverlayBlurs();
  }

  void Update(gfx::AcceleratedWidget native_view,
              const jaal_view_options& options) {
    auto it = FindAttached(native_view);
    CHECK(it != attached_.end());
    it->options = options;
    if (options.backdrop_blur > 0 && !it->blur) {
      // Added after the web view, so its layer is above the page's.
      it->blur = CreateBlurView();
    } else if (options.backdrop_blur <= 0 && it->blur) {
      RemoveChildViewT(it->blur.ExtractAsDangling());
    }
    if (it->blur) {
      it->blur->layer()->SetBackgroundBlur(options.backdrop_blur);
      // Blurring at half resolution is what Chrome's own blurred surfaces
      // do; a 28 DIP blur hides the difference.
      it->blur->layer()->SetBackdropFilterQuality(0.5f);
      it->blur->layer()->SetRoundedCornerRadius(
          gfx::RoundedCornersF(options.backdrop_corner_radius));
      it->blur->layer()->SetIsFastRoundedCorner(true);
    }
    InvalidateLayout();
    PlaceAttachedLater();
  }

  void Detach(gfx::AcceleratedWidget native_view) {
    auto it = FindAttached(native_view);
    if (it == attached_.end()) {
      return;
    }
    if (it->blur) {
      RemoveChildViewT(it->blur.ExtractAsDangling());
    }
    if (it->overlay) {
      ClearOverlayBlurs();
    }
    attached_.erase(it);
#if BUILDFLAG(IS_WIN)
    // Hidden from a task of its own: hiding sends the view's window messages,
    // which must not reach the app while it is inside this call.
    base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(
                       [](HWND hwnd) {
                         if (::IsWindow(hwnd)) {
                           ::ShowWindow(hwnd, SW_HIDE);
                         }
                       },
                       native_view));
#endif
  }

  // Puts the app's views back above every other child window. Chrome adds
  // child windows of its own over the page (one per page for accessibility
  // and touch input), and a new one starts on top.
  void RaiseAttached() {
#if BUILDFLAG(IS_WIN)
    for (const Attached& view : attached_) {
      if (!view.needs_parent && !view.popup_passive.has_value() &&
          ::IsWindow(view.native_view)) {
        ::SetWindowPos(view.native_view, HWND_TOP, 0, 0, 0, 0,
                       SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
      }
    }
#endif
  }

  void RepositionPopups() {
    if (std::ranges::any_of(attached_, [](const Attached& view) {
          return view.popup_passive.has_value();
        })) {
      PlaceAttachedLater();
    }
  }

  // The topmost of the app's views that is shown at a screen point.
  gfx::AcceleratedWidget AttachedAt(const gfx::Point& screen_point,
                                    bool wheel = false) const {
#if BUILDFLAG(IS_WIN)
    for (const Attached& view : base::Reversed(attached_)) {
      RECT rect = {};
      if (::IsWindowVisible(view.native_view) &&
          ::GetWindowRect(view.native_view, &rect) &&
          screen_point.x() >= rect.left && screen_point.x() < rect.right &&
          screen_point.y() >= rect.top && screen_point.y() < rect.bottom) {
        if (view.overlay &&
            ::SendMessage(view.native_view,
                          wheel ? kOverlayWheelHit : WM_NCHITTEST, 0,
                          MAKELPARAM(screen_point.x(), screen_point.y())) !=
                (wheel ? TRUE : HTCLIENT)) {
          continue;
        }
        return view.native_view;
      }
    }
#endif
    return gfx::kNullAcceleratedWidget;
  }

  bool IsAttachedOrChild(gfx::AcceleratedWidget window) const {
#if BUILDFLAG(IS_WIN)
    for (const Attached& view : attached_) {
      if (view.native_view == window || ::IsChild(view.native_view, window)) {
        return true;
      }
    }
#endif
    return false;
  }

  // views::View:
  void OnPaint(gfx::Canvas* canvas) override {
    if (!style_) {
      return;
    }
    if (paint_) {
      PaintChrome(canvas);
    } else {
      cc::PaintFlags background;
      background.setShader(gfx::CreateGradientShader(
          gfx::Point(0, 0), gfx::Point(0, height()), style_->background_top,
          style_->background_bottom));
      canvas->DrawRect(GetLocalBounds(), background);
    }

    // Under the page: its shadow, and the fill that shows outside the page's
    // rounded corners. The page itself covers the rest.
    const gfx::RectF page(web_view_->bounds());
    if (page.IsEmpty()) {
      return;
    }
    if (SkColorGetA(style_->page_shadow_color)) {
      cc::PaintFlags shadow;
      shadow.setAntiAlias(true);
      // The shape itself sits under the page; only its shadow shows.
      shadow.setColor(style_->page_shadow_color);
      shadow.setLooper(gfx::CreateShadowDrawLooper({gfx::ShadowValue(
          gfx::Vector2d(0, static_cast<int>(style_->page_shadow_offset_y)),
          style_->page_shadow_blur, style_->page_shadow_color)}));
      canvas->DrawRoundRect(page, style_->page_corner_radius, shadow);
    }
    if (SkColorGetA(style_->page_outline_color)) {
      cc::PaintFlags outline;
      outline.setAntiAlias(true);
      outline.setStyle(cc::PaintFlags::kStroke_Style);
      outline.setStrokeWidth(1.0f);
      outline.setColor(style_->page_outline_color);
      gfx::RectF ring = page;
      ring.Outset(0.5f);
      canvas->DrawRoundRect(ring, style_->page_corner_radius + 0.5f, outline);
    }
  }

  // The window's paint, at its opacity: under 1, the blurred desktop
  // shows through it.
  void PaintChrome(gfx::Canvas* canvas) {
    const gfx::Rect bounds = GetLocalBounds();
    const jaal_window_paint& paint = *paint_;
    canvas->SaveLayerAlpha(static_cast<uint8_t>(
        std::clamp(paint.opacity, 0.f, 1.f) * 255.f + 0.5f));
    canvas->DrawColor(paint.base);
    const uint32_t layers =
        std::min<uint32_t>(paint.layer_count, JAAL_PAINT_MAX_LAYERS);
    // A C array from the API, bounded by the count checked above.
    for (const jaal_paint_layer& layer :
         base::span(paint.layers).first(layers)) {
      PaintLayer(canvas, bounds, layer);
    }
    if (paint.stars) {
      PaintStars(canvas, bounds, std::min<uint32_t>(paint.stars, 400));
    }
    if (paint.grain > 0) {
      // As the design does it: grey noise, overlaid at 40% of the grain.
      cc::PaintFlags grain;
      grain.setShader(cc::PaintShader::MakeImage(
          GrainTile(), SkTileMode::kRepeat, SkTileMode::kRepeat, nullptr));
      grain.setBlendMode(SkBlendMode::kOverlay);
      grain.setAlphaf(std::clamp(paint.grain, 0.f, 1.f) * 0.4f);
      canvas->DrawRect(bounds, grain);
    }
    canvas->Restore();
  }

  void Layout(PassKey) override {
    const gfx::Rect client = GetLocalBounds();
    web_view_->SetBoundsRect(page_placement_
                                 ? ResolvePlacement(*page_placement_, client)
                                 : page_rect_.value_or(client));
    // The page's shadow is painted here, around wherever the page is.
    SchedulePaint();
    for (const Attached& view : attached_) {
      if (view.blur && !view.popup_passive.has_value()) {
        LayoutAttachedBlur(view,
                           ResolvePlacement(view.options.placement, client));
      }
    }
    LayoutOverlayBlurs();
    // Moving a child HWND sends it WM_SIZE at once. While the app is inside
    // one of its own engine calls that would re-enter it, so it waits for
    // the next task; a resize by the user places the views right here, in
    // step with the page.
    if (Engine::Get().in_api_call()) {
      PlaceAttachedLater();
    } else {
      PlaceAttached();
    }
  }

 private:
  struct Attached {
    gfx::AcceleratedWidget native_view = gfx::kNullAcceleratedWidget;
    jaal_view_options options = {};
    raw_ptr<views::View> blur = nullptr;
    // True until the view has been made a child of the window.
    bool needs_parent = false;
    bool overlay = false;
    // Set only for an owned popup. True means it never takes focus.
    std::optional<bool> popup_passive;
  };

  views::View* CreateBlurView() {
    auto blur = std::make_unique<views::View>();
    blur->SetPaintToLayer();
    blur->layer()->SetName("JaalBackdropBlur");
    blur->layer()->SetFillsBoundsOpaquely(false);
    // A layer that paints nothing can be skipped along with its backdrop
    // filter, so it paints one step above transparent.
    blur->SetBackground(
        views::CreateSolidBackground(SkColorSetARGB(1, 255, 255, 255)));
    blur->SetCanProcessEventsWithinSubtree(false);
    return AddChildView(std::move(blur));
  }

  void LayoutAttachedBlur(const Attached& view, gfx::Rect bounds) {
    bounds.Inset(view.options.backdrop_inset);
    view.blur->SetBoundsRect(bounds);
    view.blur->SetVisible(view.options.visible);
    // The filter needs explicit rounded bounds even when its layer is rounded.
    view.blur->layer()->SetBackdropFilterBounds(
        gfx::RRectF(gfx::RectF(gfx::SizeF(bounds.size())),
                    view.options.backdrop_corner_radius));
  }

  void ClearOverlayBlurs() {
    for (auto& blur : overlay_layers_) {
      RemoveChildViewT(blur.ExtractAsDangling());
    }
    overlay_layers_.clear();
    overlay_blurs_.clear();
  }

  void LayoutOverlayBlurs() {
    if (overlay_blurs_.empty() && overlay_layers_.empty()) {
      return;
    }
    const float scale = GetWidget()->GetCompositor()->device_scale_factor();
    const gfx::Size size =
        gfx::ScaleToRoundedRect(ConvertRectToWidget(GetLocalBounds()), scale)
            .size();
    if (scale != overlay_scale_ || size != overlay_size_) {
      ClearOverlayBlurs();
      return;
    }

    size_t used = 0;
    for (const auto& filter : overlay_blurs_) {
      const gfx::RectF body(filter.x, filter.y, filter.width, filter.height);
      gfx::RectF clip(filter.clip_x, filter.clip_y, filter.clip_width,
                      filter.clip_height);
      clip.Intersect(body);
      clip.Intersect(gfx::RectF(web_view_->bounds()));
      if (clip.IsEmpty()) {
        continue;
      }
      if (used == overlay_layers_.size()) {
        overlay_layers_.push_back(CreateBlurView());
      }
      auto* blur = overlay_layers_[used++].get();
      const gfx::Rect bounds = gfx::ToEnclosingRect(clip);
      blur->SetBoundsRect(bounds);
      blur->layer()->SetBackgroundBlur(filter.sigma);
      blur->layer()->SetBackdropFilterQuality(0.5f);
      gfx::RectF rounded_body = body;
      rounded_body.Offset(-bounds.x(), -bounds.y());
      blur->layer()->SetBackdropFilterBounds(
          gfx::RRectF(rounded_body, filter.radius));
    }
    while (overlay_layers_.size() > used) {
      RemoveChildViewT(overlay_layers_.back().ExtractAsDangling());
      overlay_layers_.pop_back();
    }
  }

  std::vector<Attached>::iterator FindAttached(
      gfx::AcceleratedWidget native_view) {
    return std::ranges::find(attached_, native_view, &Attached::native_view);
  }
  std::vector<Attached>::const_iterator FindAttached(
      gfx::AcceleratedWidget native_view) const {
    return std::ranges::find(attached_, native_view, &Attached::native_view);
  }

  void PlaceAttachedLater() {
    if (place_pending_) {
      return;
    }
    place_pending_ = true;
    base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
        FROM_HERE, base::BindOnce(&PageAreaView::PlaceAttachedFromTask,
                                  weak_factory_.GetWeakPtr()));
  }

  void PlaceAttachedFromTask() {
    place_pending_ = false;
    PlaceAttached();
  }

  void PlaceAttached() {
#if BUILDFLAG(IS_WIN)
    if (!GetWidget()) {
      return;
    }
    const HWND parent = views::HWNDForWidget(GetWidget());
    const float scale = GetWidget()->GetCompositor()->device_scale_factor();
    // The app destroys its own views; forget the ones that are gone.
    std::erase_if(attached_, [this](Attached& view) {
      if (::IsWindow(view.native_view)) {
        return false;
      }
      if (view.blur) {
        RemoveChildViewT(view.blur.ExtractAsDangling());
      }
      if (view.overlay) {
        ClearOverlayBlurs();
      }
      return true;
    });
    for (Attached& view : attached_) {
      const HWND hwnd = view.native_view;
      if (view.popup_passive.has_value()) {
        PlacePopup(view, parent, scale);
        continue;
      }
      if (view.needs_parent) {
        view.needs_parent = false;
        const LONG_PTR ex_style = ::GetWindowLongPtr(hwnd, GWL_EXSTYLE);
        ::SetWindowLongPtr(hwnd, GWL_EXSTYLE,
                           ex_style & ~(WS_EX_TOOLWINDOW | WS_EX_APPWINDOW));
        ::SetWindowLongPtr(hwnd, GWL_STYLE, WS_CHILD | WS_CLIPSIBLINGS);
        ::SetParent(hwnd, parent);
        ::SetWindowPos(hwnd, nullptr, 0, 0, 0, 0,
                       SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER |
                           SWP_NOACTIVATE | SWP_FRAMECHANGED);
      }
      // Widget coordinates are the HWND's client area, in DIPs.
      const gfx::Rect bounds = gfx::ScaleToRoundedRect(
          ConvertRectToWidget(
              ResolvePlacement(view.options.placement, GetLocalBounds())),
          scale);
      // In attach order, each to the top: later views end above earlier
      // ones, and all of them above Chrome's own child windows.
      ::SetWindowPos(hwnd, HWND_TOP, bounds.x(), bounds.y(), bounds.width(),
                     bounds.height(),
                     SWP_NOACTIVATE | (view.options.visible ? SWP_SHOWWINDOW
                                                            : SWP_HIDEWINDOW));
    }
#endif
  }

#if BUILDFLAG(IS_WIN)
  void PlacePopup(Attached& view, HWND parent, float scale) {
    const HWND popup = view.native_view;
    const bool opening = view.needs_parent;
    if (opening) {
      view.needs_parent = false;
      LONG_PTR style = ::GetWindowLongPtr(popup, GWL_EXSTYLE);
      style = (style & ~WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW;
      if (*view.popup_passive) {
        style |= WS_EX_NOACTIVATE;
      }
      ::SetWindowLongPtr(popup, GWL_EXSTYLE, style);
      ::SetWindowLongPtr(popup, GWL_STYLE, WS_POPUP);
      // For a top-level popup GWLP_HWNDPARENT sets its owner.
      ::SetWindowLongPtr(popup, GWLP_HWNDPARENT,
                         reinterpret_cast<LONG_PTR>(parent));
    }
    gfx::Rect bounds =
        gfx::ScaleToRoundedRect(ConvertRectToWidget(ResolvePlacement(
                                    view.options.placement, GetLocalBounds())),
                                scale);
    POINT origin = {bounds.x(), bounds.y()};
    ::ClientToScreen(parent, &origin);
    bounds.set_origin(gfx::Point(origin.x, origin.y));
    MONITORINFO monitor = {};
    monitor.cbSize = sizeof(monitor);
    const gfx::Point center = bounds.CenterPoint();
    if (::GetMonitorInfo(::MonitorFromPoint({center.x(), center.y()},
                                            MONITOR_DEFAULTTONEAREST),
                         &monitor)) {
      bounds.AdjustToFit(gfx::Rect(monitor.rcWork));
    }
    if (view.blur) {
      POINT popup_in_client = {bounds.x(), bounds.y()};
      ::ScreenToClient(parent, &popup_in_client);
      gfx::Rect local = gfx::ScaleToRoundedRect(
          gfx::Rect(popup_in_client.x, popup_in_client.y, bounds.width(),
                    bounds.height()),
          1.f / scale);
      gfx::Point local_origin = local.origin();
      ConvertPointFromWidget(this, &local_origin);
      local.set_origin(local_origin);
      LayoutAttachedBlur(view, local);
    }
    // Placement also runs on resize, where focus stays with its current owner.
    ::SetWindowPos(
        popup, nullptr, bounds.x(), bounds.y(), bounds.width(), bounds.height(),
        SWP_NOZORDER | SWP_NOACTIVATE |
            (view.options.visible ? SWP_SHOWWINDOW : SWP_HIDEWINDOW));
    if (opening && view.options.visible && !*view.popup_passive &&
        ::GetActiveWindow() == parent &&
        !base::CommandLine::ForCurrentProcess()->HasSwitch("jaal-background")) {
      ::SetFocus(popup);
    }
  }
#endif

  raw_ptr<views::WebView> web_view_ = nullptr;
  std::optional<gfx::Rect> page_rect_;
  std::optional<jaal_placement> page_placement_;
  std::optional<jaal_window_style> style_;
  std::optional<jaal_window_paint> paint_;
  std::vector<Attached> attached_;
  std::vector<jaal_overlay_blur> overlay_blurs_;
  std::vector<raw_ptr<views::View>> overlay_layers_;
  gfx::Size overlay_size_;
  float overlay_scale_ = 0;
  bool place_pending_ = false;
  base::WeakPtrFactory<PageAreaView> weak_factory_{this};
};

// Copied from WebUIBrowserWindow::WidgetDelegate, without the WebUI client
// view.
class JaalBrowserWindow::WidgetDelegate : public views::WidgetDelegate {
 public:
  explicit WidgetDelegate(JaalBrowserWindow* window) : window_(window) {
    const auto& params =
        BrowserInitState::From(window_->browser())->create_params();
    SetCanResize(params.can_resize);
    SetCanMaximize(params.can_maximize);
    SetCanFullscreen(params.can_fullscreen);
    SetCanMinimize(true);
  }

  // views::WidgetDelegate:
  bool ShouldSaveWindowPlacement() const override {
    // Fullscreen bounds aren't the window's real placement.
    return !window_->IsFullscreen() &&
           chrome::ShouldSaveWindowPlacement(window_->browser());
  }

  void SaveWindowPlacement(const gfx::Rect& bounds,
                           ui::mojom::WindowShowState show_state) override {
    CHECK(ShouldSaveWindowPlacement());
    views::WidgetDelegate::SaveWindowPlacement(bounds, show_state);
    chrome::SaveWindowPlacement(window_->browser(), bounds, show_state);
  }

  bool GetSavedWindowPlacement(
      const views::Widget* widget,
      gfx::Rect* bounds,
      ui::mojom::WindowShowState* show_state) const override {
    chrome::GetSavedWindowBoundsAndShowState(window_->browser(), bounds,
                                             show_state);
    return true;
  }

  std::u16string GetWindowTitle() const override {
    return WindowMetadataController::From(window_->browser())
        ->GetWindowTitleForCurrentTab(/*include_app_name=*/true);
  }

 private:
  raw_ptr<JaalBrowserWindow> window_;
};

JaalBrowserWindow::JaalBrowserWindow(BrowserWindowInterface* browser)
    : browser_(browser),
      frameless_(Engine::Get().creating_window_options().frameless != 0) {
  location_bar_ = std::make_unique<JaalLocationBar>(browser_);
  widget_delegate_ = std::make_unique<WidgetDelegate>(this);
  widget_ = std::make_unique<views::Widget>();
  widget_->AddObserver(this);

  views::Widget::InitParams params(
      views::Widget::InitParams::CLIENT_OWNS_WIDGET);
  params.name = "JaalBrowserWindow";
  chrome::GetSavedWindowBoundsAndShowState(browser_, &params.bounds,
                                           &params.show_state);
  params.delegate = widget_delegate_.get();
  widget_->Init(std::move(params));
  widget_->SetNativeWindowProperty(kJaalBrowserWindowKey, this);
  // Lets beforeunload handlers cancel a close before the window hides.
  widget_->MakeCloseSynchronous(base::BindOnce(
      &JaalBrowserWindow::OnWindowCloseRequested, base::Unretained(this)));

  // IsWebUIBrowserEnabled() answers true in jaal, so Chrome gave this browser
  // Webium's element tracker, which needs the widget.
  if (auto* elements = BrowserElementsWebUiBrowser::From(browser_)) {
    elements->Init(widget_.get());
  }

  // A framed widget takes its contents through the client view.
  page_area_ = widget_->SetClientContentsView(
      std::make_unique<PageAreaView>(browser_->GetProfile()));
  web_view_ = page_area_->web_view();

  modal_dialog_host_ = std::make_unique<JaalModalDialogHost>(this);

  prompt_anchor_ = page_area_->AddChildView(std::make_unique<views::View>());
  // It only marks a place; clicks there belong to the app's view above.
  prompt_anchor_->SetCanProcessEventsWithinSubtree(false);
  // The top left corner until the app says where its address field is.
  prompt_anchor_->SetBoundsRect(gfx::Rect(0, 0, 1, 1));
  location_bar_->SetPromptAnchor(prompt_anchor_);
  toolbar_button_provider_ =
      std::make_unique<JaalToolbarButtonProvider>(browser_, prompt_anchor_);
  // Chrome's own handler: it registers itself with the browser and anchors
  // every autofill prompt through the provider.
  autofill_bubble_handler_ = std::make_unique<autofill::AutofillBubbleHandlerImpl>(
      browser_, toolbar_button_provider_.get());

  // Chrome makes this registry only for its own window kinds, which have
  // a focus manager it knows how to find.
  extension_shortcuts_ = std::make_unique<ExtensionKeybindingRegistryViews>(
      browser_, extensions::ExtensionKeybindingRegistry::ALL_EXTENSIONS,
      widget_->GetFocusManager());

  paint_as_active_subscription_ =
      widget_->RegisterPaintAsActiveChangedCallback(base::BindRepeating(
          &JaalBrowserWindow::PaintAsActiveChanged, base::Unretained(this)));

#if BUILDFLAG(IS_WIN)
  // Sees a mouse press on the page before the page does, to take keyboard
  // focus back from the app's views.
  widget_->GetNativeWindow()->AddPreTargetHandler(this);
  ui::HWNDSubclass::AddFilterToTarget(views::HWNDForWidget(widget_.get()),
                                      this);
  if (frameless_) {
    // Makes Windows ask for the client area again, now that the filter
    // answers.
    ::SetWindowPos(views::HWNDForWidget(widget_.get()), nullptr, 0, 0, 0, 0,
                   SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE |
                       SWP_FRAMECHANGED);
  }
#endif

  Engine::Get().OnWindowCreated(this);
}

JaalBrowserWindow::~JaalBrowserWindow() {
#if BUILDFLAG(IS_WIN)
  ui::HWNDSubclass::RemoveFilterFromAllTargets(this);
#endif
  Engine::Get().OnWindowDestroyed(this);
  browser_->GetFeatures().TearDownPreBrowserWindowDestruction();
  extension_shortcuts_.reset();
  autofill_bubble_handler_.reset();
  toolbar_button_provider_.reset();
  location_bar_->SetPromptAnchor(nullptr);
  prompt_anchor_ = nullptr;
  modal_dialog_host_.reset();
  // Every pointer into the widget's views is cleared before the widget
  // takes its views down: a raw_ptr left pointing at a freed view stops the
  // browser in builds with the dangling-pointer check.
  popup_anchor_ = nullptr;
  web_view_ = nullptr;
  page_area_ = nullptr;
  widget_->RemoveObserver(this);
  widget_.reset();
}

// static
JaalBrowserWindow* JaalBrowserWindow::FromBrowser(
    BrowserWindowInterface* browser) {
  if (!browser->GetWindow() || !browser->GetWindow()->GetNativeWindow()) {
    return nullptr;
  }
  views::Widget* widget = views::Widget::GetWidgetForNativeWindow(
      browser->GetWindow()->GetNativeWindow());
  return widget ? static_cast<JaalBrowserWindow*>(
                      widget->GetNativeWindowProperty(kJaalBrowserWindowKey))
                : nullptr;
}

void JaalBrowserWindow::SetPageRect(std::optional<gfx::Rect> rect) {
  page_area_->SetPageRect(rect);
  modal_dialog_host_->NotifyPositionRequiresUpdate();
}

void JaalBrowserWindow::SetPagePlacement(const jaal_placement& placement) {
  page_area_->SetPagePlacement(placement);
  modal_dialog_host_->NotifyPositionRequiresUpdate();
}

jaal_status JaalBrowserWindow::AttachView(void* native_view,
                                          const jaal_view_options& options,
                                          bool overlay,
                                          std::optional<bool> popup_passive) {
#if BUILDFLAG(IS_WIN)
  const HWND hwnd = static_cast<HWND>(native_view);
  // A window of another thread would make every placement a cross-thread
  // SendMessage.
  if (!::IsWindow(hwnd) ||
      ::GetWindowThreadProcessId(hwnd, nullptr) != ::GetCurrentThreadId()) {
    return JAAL_ERR_INVALID;
  }
  if (page_area_->HasAttached(hwnd) || (overlay && page_area_->HasOverlay())) {
    return JAAL_ERR_INVALID;
  }
  page_area_->Attach(hwnd, options, overlay, popup_passive);
  return JAAL_OK;
#else
  return JAAL_ERR_UNSUPPORTED;
#endif
}

jaal_status JaalBrowserWindow::AttachOverlay(void* native_view) {
  jaal_view_options options = {};
  options.struct_size = sizeof(options);
  options.visible = true;
  options.placement.left = 0;
  options.placement.right = 0;
  options.placement.top = 0;
  options.placement.bottom = 0;
  options.placement.width = JAAL_AUTO;
  options.placement.height = JAAL_AUTO;
  return AttachView(native_view, options, true);
}

void JaalBrowserWindow::SetOverlayBlurs(
    uint32_t pixel_width,
    uint32_t pixel_height,
    float scale,
    base::span<const jaal_overlay_blur> blurs) {
  if (page_area_->HasOverlay()) {
    page_area_->SetOverlayBlurs(pixel_width, pixel_height, scale, blurs);
  }
}

jaal_status JaalBrowserWindow::UpdateView(void* native_view,
                                          const jaal_view_options& options) {
#if BUILDFLAG(IS_WIN)
  const HWND hwnd = static_cast<HWND>(native_view);
  if (!page_area_->HasAttached(hwnd)) {
    return JAAL_ERR_GONE;
  }
  page_area_->Update(hwnd, options);
  return JAAL_OK;
#else
  return JAAL_ERR_UNSUPPORTED;
#endif
}

jaal_status JaalBrowserWindow::DetachView(void* native_view) {
#if BUILDFLAG(IS_WIN)
  const HWND hwnd = static_cast<HWND>(native_view);
  if (!page_area_->HasAttached(hwnd)) {
    return JAAL_ERR_GONE;
  }
  page_area_->Detach(hwnd);
  return JAAL_OK;
#else
  return JAAL_ERR_UNSUPPORTED;
#endif
}

namespace {

// jaal's checks start the browser while someone is using the machine. With
// --jaal-background its windows open behind every other window and never
// take activation, so they neither cover what the user is doing nor catch
// their typing.
bool OpensInBackground() {
  static const bool background =
      base::CommandLine::ForCurrentProcess()->HasSwitch("jaal-background");
  return background;
}

}  // namespace

void JaalBrowserWindow::FocusPage() {
  composer_input_until_ = base::TimeTicks();
  // Posted: moving focus sends WM_KILLFOCUS to the app's view, which must
  // not reach the app while it is inside this call.
  base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE,
      base::BindOnce(
          [](base::WeakPtr<JaalBrowserWindow> window) {
            if (!window) {
              return;
            }
#if BUILDFLAG(IS_WIN)
            const HWND hwnd = views::HWNDForWidget(window->widget_.get());
            // Focus on an inactive window activates it, and aura's focus
            // brings it to the front while the user is idle. A background
            // window is never activated: it keeps its page's focus as is.
            if (OpensInBackground() && ::GetActiveWindow() != hwnd) {
              return;
            }
            if (::IsWindow(hwnd) && ::GetFocus() != hwnd) {
              ::SetFocus(hwnd);
            }
#endif
            if (content::WebContents* contents =
                    window->web_view_->GetWebContents()) {
              contents->Focus();
            }
          },
          weak_factory_.GetWeakPtr()));
}

void JaalBrowserWindow::SetStyle(const jaal_window_style& style) {
  page_area_->SetStyle(style);
}

void JaalBrowserWindow::SetPaint(const jaal_window_paint& paint) {
  page_area_->SetPaint(paint);
#if BUILDFLAG(IS_WIN)
  const HWND hwnd = views::HWNDForWidget(widget_.get());
  const bool glass = paint.blur_behind && paint.opacity < 1.f;
  if (!glass_dark_ || glass != blurs_behind_ ||
      (glass && *glass_dark_ != !!paint.dark)) {
    blurs_behind_ = glass;
    glass_dark_ = !!paint.dark;
    // The system backdrop is drawn in the window's frame. Spread over the
    // whole client area, it shows wherever the paint lets it: Chrome draws
    // this window's contents with alpha (the native frame needs it).
    // Spread up from the bottom edge, not as a "sheet of glass" (-1): a
    // frame spread from the top brings Windows' own caption buttons with
    // it, and they showed through the clear sidebar at the top right.
    if (!glass) {
      SetGlassAccent(hwnd, false, paint.dark);
    }
    MARGINS margins = glass ? MARGINS{0, 0, 0, 32767} : MARGINS{0, 0, 0, 0};
    ::DwmExtendFrameIntoClientArea(hwnd, &margins);
    DWM_SYSTEMBACKDROP_TYPE backdrop =
        glass ? DWMSBT_NONE : DWMSBT_MAINWINDOW;
    ::DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop,
                            sizeof(backdrop));
    if (glass && !SetGlassAccent(hwnd, true, paint.dark)) {
      LOG(WARNING) << "jaal: accent policy unavailable";
      backdrop = DWMSBT_TRANSIENTWINDOW;
      ::DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop,
                              sizeof(backdrop));
    }
  }
  // The blur takes a light or dark tint of its own.
  BOOL dark = paint.dark ? TRUE : FALSE;
  ::DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark,
                          sizeof(dark));
#endif
}

void JaalBrowserWindow::ShowExtensionPopup(
    std::unique_ptr<extensions::ExtensionViewHost> host,
    const gfx::Rect& anchor) {
  if (!page_area_) {
    return;
  }
  if (!popup_anchor_) {
    popup_anchor_ = page_area_->AddChildView(std::make_unique<views::View>());
    // It only marks a place; clicks there belong to the app's view above.
    popup_anchor_->SetCanProcessEventsWithinSubtree(false);
  }
  // PageAreaView's layout leaves views it doesn't know where they are.
  popup_anchor_->SetBoundsRect(anchor);
  // TOP_LEFT: the popup hangs below the button and grows to the right, away
  // from the sidebar's left edge.
  ExtensionPopup::ShowPopup(browser_, std::move(host),
                            views::BubbleAnchor(popup_anchor_.get()),
                            views::BubbleBorder::TOP_LEFT,
                            PopupShowAction::kShow, base::DoNothing());
}

gfx::Rect JaalBrowserWindow::GetPromptAnchor() const {
  return prompt_anchor_ ? prompt_anchor_->bounds() : gfx::Rect();
}

void JaalBrowserWindow::SetPromptAnchor(const gfx::Rect& anchor) {
  if (prompt_anchor_) {
    // PageAreaView's layout leaves views it doesn't know where they are.
    prompt_anchor_->SetBoundsRect(anchor);
  }
}

void JaalBrowserWindow::BeginDrag() {
#if BUILDFLAG(IS_WIN)
  // The move follows the real mouse until its button comes up. A check's
  // posted press has no real button behind it, and the window would follow
  // the pointer of the person at the machine.
  if (OpensInBackground()) {
    return;
  }
  // Posted: the move runs a loop of its own until the button comes up, and
  // the app must be out of its call by then.
  base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](HWND hwnd) {
                       if (!::IsWindow(hwnd)) {
                         return;
                       }
                       // The app's view captured the mouse on the press.
                       ::ReleaseCapture();
                       // Windows' own move, which follows the mouse until its
                       // button comes up and snaps to the screen's edges. Not
                       // a WM_NCLBUTTONDOWN on the caption: views holds that
                       // back until this window sees the mouse move, and the
                       // mouse moves over the app's view, so it never did.
                       ::SendMessage(hwnd, WM_SYSCOMMAND, SC_MOVE | HTCAPTION,
                                     0);
                     },
                     views::HWNDForWidget(widget_.get())));
#endif
}

jaal_window_state JaalBrowserWindow::GetState() const {
  if (IsMinimized()) {
    return JAAL_WINDOW_MINIMIZED;
  }
  if (IsFullscreen()) {
    return JAAL_WINDOW_FULLSCREEN;
  }
  return IsMaximized() ? JAAL_WINDOW_MAXIMIZED : JAAL_WINDOW_NORMAL;
}

void JaalBrowserWindow::SetState(jaal_window_state state) {
  if (state == GetState()) {
    return;
  }
  auto* fullscreen =
      ExclusiveAccessManager::From(browser_)->fullscreen_controller();
  if (IsFullscreen()) {
    // Through Chrome's controller, so tab fullscreen and its own state end
    // too.
    if (fullscreen->IsFullscreenForBrowser()) {
      fullscreen->ToggleBrowserFullscreenMode(/*user_initiated=*/true);
    } else {
      ExitFullscreen();
    }
  }
  switch (state) {
    case JAAL_WINDOW_NORMAL:
      if (IsMinimized() || IsMaximized()) {
        widget_->Restore();
      }
      break;
    case JAAL_WINDOW_MINIMIZED:
      widget_->Minimize();
      break;
    case JAAL_WINDOW_MAXIMIZED:
      widget_->Maximize();
      break;
    case JAAL_WINDOW_FULLSCREEN:
      fullscreen->ToggleBrowserFullscreenMode(/*user_initiated=*/true);
      break;
  }
}

gfx::Size JaalBrowserWindow::GetClientSize() const {
  return page_area_->size();
}

float JaalBrowserWindow::GetScale() const {
  return widget_->GetCompositor()->device_scale_factor();
}

gfx::Rect JaalBrowserWindow::GetContentsBoundsInScreen() const {
  return web_view_->GetBoundsInScreen();
}

gfx::Rect JaalBrowserWindow::GetContentsBoundsInWidget() const {
  return web_view_->ConvertRectToWidget(web_view_->GetLocalBounds());
}

void JaalBrowserWindow::OnMouseEvent(ui::MouseEvent* event) {
#if BUILDFLAG(IS_WIN)
  // Windows leaves keyboard focus on a child window when the user clicks its
  // already-active parent, so a click on the page takes focus back from the
  // app's views here.
  if (event->type() == ui::EventType::kMousePressed) {
    const HWND hwnd = views::HWNDForWidget(widget_.get());
    // A background window (jaal's checks post their clicks) is never
    // activated, and focusing an inactive window would.
    const bool may_activate =
        !OpensInBackground() || ::GetActiveWindow() == hwnd;
    if (::GetFocus() != hwnd && may_activate) {
      ::SetFocus(hwnd);
    }
  }
#endif
}

#if BUILDFLAG(IS_WIN)
bool JaalBrowserWindow::FilterMessage(HWND hwnd,
                                      UINT message,
                                      WPARAM w_param,
                                      LPARAM l_param,
                                      LRESULT* l_result) {
  switch (message) {
    case WM_NCCALCSIZE:
      if (frameless_ && w_param) {
        auto* params = reinterpret_cast<NCCALCSIZE_PARAMS*>(l_param);
        const LONG top = params->rgrc[0].top;
        // The default takes the title bar and the sizing borders out of the
        // client area. The borders stay (they give resizing, snapping, the
        // shadow and rounded corners); the title bar's height goes back to
        // the client.
        *l_result = ::DefWindowProc(hwnd, message, w_param, l_param);
        params->rgrc[0].top = top;
        if (::IsZoomed(hwnd)) {
          // A maximized window hangs over the screen's edge by the border's
          // thickness on every side.
          const UINT dpi = ::GetDpiForWindow(hwnd);
          params->rgrc[0].top += ::GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) +
                                 ::GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        }
        return true;
      }
      break;
    case WM_NCHITTEST:
      if (frameless_) {
        // The left, right and bottom sizing borders are outside the client
        // area, where the default finds them. The top one is now inside it.
        LRESULT hit = ::DefWindowProc(hwnd, message, w_param, l_param);
        // Screen coordinates, signed: a second monitor can sit at negative
        // ones. (windowsx.h has macros for this, and others that rename
        // IsMinimized and IsMaximized.)
        const int x = static_cast<short>(LOWORD(l_param));
        const int y = static_cast<short>(HIWORD(l_param));
        if (hit == HTCLIENT && !IsFullscreen()) {
          RECT window = {};
          ::GetWindowRect(hwnd, &window);
          const UINT dpi = ::GetDpiForWindow(hwnd);
          const int border = ::GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) +
                             ::GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
          // The strip of frame above the page holds the window, as a title
          // bar does: with the sidebar hidden it is the only place to grab.
          // Its top edge still resizes, thinner than the system's border.
          POINT client = {x, y};
          ::ScreenToClient(hwnd, &client);
          const float scale = GetScale();
          const gfx::Rect page = GetContentsBoundsInWidget();
          const bool above_page =
              client.y < page.y() * scale && client.x >= page.x() * scale &&
              client.x < page.right() * scale &&
              !page_area_->AttachedAt(gfx::Point(x, y));
          const bool zoomed = ::IsZoomed(hwnd);
          const int resize_band = above_page ? border / 2 : border;
          if (!zoomed && y < window.top + resize_band) {
            hit = x < window.left + 2 * border    ? HTTOPLEFT
                  : x >= window.right - 2 * border ? HTTOPRIGHT
                                                   : HTTOP;
          } else if (above_page) {
            hit = HTCAPTION;
          }
        }
        *l_result = hit;
        return true;
      }
      break;
    case WM_MOUSEWHEEL:
    case WM_MOUSEHWHEEL: {
      // Windows sends the wheel to the window with keyboard focus, which is
      // this one while a page has it, not to the child under the pointer.
      // Over one of the app's views, the wheel is that view's.
      const HWND target = page_area_->AttachedAt(
          gfx::Point(static_cast<short>(LOWORD(l_param)),
                     static_cast<short>(HIWORD(l_param))),
          /*wheel=*/true);
      const HWND capture = ::GetCapture();
      if (target && (!capture || capture == target) && !forwarding_wheel_) {
        // The view passes a wheel it doesn't want back up to its parent.
        base::AutoReset<bool> forwarding(&forwarding_wheel_, true);
        *l_result = ::SendMessage(target, message, w_param, l_param);
        return true;
      }
      break;
    }
    case WM_PARENTNOTIFY:
      // Chrome made a child window of its own; it starts above the app's
      // views.
      if (LOWORD(w_param) == WM_CREATE) {
        RaiseAttachedViewsLater();
      }
      break;
    case WM_KILLFOCUS:
      // Keyboard focus went to one of the app's views. Chrome's text input
      // (TSF) is bound to the thread, not the window, so without this an IME
      // would keep composing into the page.
      if (page_area_->IsAttachedOrChild(reinterpret_cast<HWND>(w_param))) {
        if (ui::InputMethod* input_method = widget_->GetInputMethod()) {
          input_method->OnBlur();
        }
        app_view_has_focus_ = true;
      }
      break;
    case WM_SETFOCUS:
      if (app_view_has_focus_) {
        app_view_has_focus_ = false;
        if (ui::InputMethod* input_method = widget_->GetInputMethod()) {
          input_method->OnFocus();
        }
      }
      break;
  }
  // Chrome handles everything else as before.
  return false;
}
#endif

void JaalBrowserWindow::RaiseAttachedViewsLater() {
  base::SequencedTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE, base::BindOnce(
                     [](base::WeakPtr<JaalBrowserWindow> window) {
                       if (window && window->page_area_) {
                         window->page_area_->RaiseAttached();
                       }
                     },
                     weak_factory_.GetWeakPtr()));
}

void JaalBrowserWindow::DeleteBrowserWindow() {
  delete this;
}

// Copied from WebUIBrowserWindow::Show(), which copies BrowserView::Show().
void JaalBrowserWindow::Show() {
  if (OpensInBackground()) {
    if (!widget_->IsVisible()) {
      widget_->ShowInactive();
#if BUILDFLAG(IS_WIN)
      ::SetWindowPos(views::HWNDForWidget(widget_.get()), HWND_BOTTOM, 0, 0, 0,
                     0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
#endif
      if (content::WebContents* contents = web_view_->GetWebContents()) {
        contents->SetInitialFocus();
      }
    }
    return;
  }
#if !BUILDFLAG(IS_WIN) && !BUILDFLAG(IS_CHROMEOS)
  // The browser must be the active one as soon as Show() is called; other
  // platforms only report activation on the next loop turn.
  BrowserActiveStateManager::From(browser_)->DidBecomeActive();
#endif
  if (widget_->IsVisible()) {
    widget_->Activate();
    return;
  }
  widget_->Show();
  if (content::WebContents* contents = web_view_->GetWebContents()) {
    contents->SetInitialFocus();
  }
}

void JaalBrowserWindow::PaintAsActiveChanged() {
  if (widget_->ShouldPaintAsActive()) {
    BrowserActiveStateManager::From(browser_)->DidBecomeActive();
  } else {
    BrowserActiveStateManager::From(browser_)->DidBecomeInactive();
  }
}

void JaalBrowserWindow::ShowInactive() {
  if (!widget_->IsVisible()) {
    widget_->ShowInactive();
  }
}

void JaalBrowserWindow::Hide() {
  widget_->Hide();
}

bool JaalBrowserWindow::IsVisible() const {
  return widget_->IsVisible();
}

void JaalBrowserWindow::SetBounds(const gfx::Rect& bounds) {
  widget_->SetBounds(bounds);
}

void JaalBrowserWindow::Close() {
  // The last Close, once the tabs are gone, finishes the browser's close as
  // Chrome's own window does (BrowserView::CanClose): OnWindowClosing() then
  // schedules the browser's deletion. Webium's window leaves that to
  // UnloadController's ProcessPendingTabs task, which isn't posted when the
  // tabs close from inside a callback that holds one of its weak pointers,
  // as the answer to "Closing cancels the downloads" does. The window then
  // closed and the browser behind it lived on. A second call is a no-op.
  if (browser_->GetTabStripModel()->empty()) {
    UnloadController::From(browser_)->OnWindowClosing();
  }
  // Doesn't close at once: the OS asks back through OnWindowCloseRequested(),
  // where beforeunload handlers may stop it. Once they pass, Chrome calls
  // Close() again and the window really closes.
  widget_->Close();
}

// Copied from WebUIBrowserWindow::OnWindowCloseRequested().
void JaalBrowserWindow::OnWindowCloseRequested(
    views::Widget::ClosedReason close_reason) {
  if (!UnloadController::From(browser_)->HandleBeforeClose()) {
    // The synchronous close callback is used up by each Close(), and Close()
    // usually runs twice on the way out.
    widget_->MakeCloseSynchronous(base::BindOnce(
        &JaalBrowserWindow::OnWindowCloseRequested, base::Unretained(this)));
    return;
  }
  UnloadController::From(browser_)->OnWindowClosing();
  if (!browser_->GetTabStripModel()->empty()) {
    // Hide now so the window looks closed, and close the tabs so their
    // renderers can shut down. We're called again once the strip is empty.
    widget_->Hide();
  }
}

void JaalBrowserWindow::Activate() {
  if (OpensInBackground()) {
    return;
  }
  widget_->Activate();
}

void JaalBrowserWindow::Deactivate() {
  widget_->Deactivate();
}

bool JaalBrowserWindow::IsActive() const {
  return widget_->IsActive();
}

void JaalBrowserWindow::FlashFrame(bool flash) {
  widget_->FlashFrame(flash);
}

ui::ZOrderLevel JaalBrowserWindow::GetZOrderLevel() const {
  return widget_->GetZOrderLevel();
}

void JaalBrowserWindow::SetZOrderLevel(ui::ZOrderLevel order) {
  widget_->SetZOrderLevel(order);
}

gfx::NativeWindow JaalBrowserWindow::GetNativeWindow() const {
  return widget_->GetNativeWindow();
}

bool JaalBrowserWindow::IsOnCurrentWorkspace() const {
  return true;
}

bool JaalBrowserWindow::IsVisibleOnScreen() const {
  return widget_->IsVisibleOnScreen();
}

void JaalBrowserWindow::SetTopControlsShownRatio(
    content::WebContents* web_contents,
    float ratio) {}

bool JaalBrowserWindow::DoBrowserControlsShrinkRendererSize(
    const content::WebContents* contents) const {
  return false;
}

ui::NativeTheme* JaalBrowserWindow::GetNativeTheme() {
  return ui::NativeTheme::GetInstanceForNativeUi();
}

const ui::ThemeProvider* JaalBrowserWindow::GetThemeProvider() const {
  return &ThemeService::GetThemeProviderForProfile(browser_->GetProfile());
}

const ui::ColorProvider* JaalBrowserWindow::GetColorProvider() const {
  return widget_->GetColorProvider();
}

int JaalBrowserWindow::GetTopControlsHeight() const {
  return 0;
}

void JaalBrowserWindow::SetTopControlsGestureScrollInProgress(
    bool in_progress) {}

std::vector<StatusBubble*> JaalBrowserWindow::GetStatusBubbles() {
  return {};
}

void JaalBrowserWindow::UpdateTitleBar() {
  widget_->UpdateWindowTitle();
}

void JaalBrowserWindow::UpdateLoadingAnimations(bool is_visible) {}

void JaalBrowserWindow::OnActiveTabChanged(content::WebContents* old_contents,
                                           content::WebContents* new_contents,
                                           int index,
                                           int reason) {
  // One web view per window; a tab switch swaps its contents, which is
  // Chrome's own path (BrowserView does the same) and hides the old page.
  web_view_->SetWebContents(new_contents);
  if (widget_->IsActive()) {
    new_contents->Focus();
  }
  // A page shown for the first time brings a child window of its own.
  RaiseAttachedViewsLater();
}

void JaalBrowserWindow::OnTabDetached(content::WebContents* contents,
                                      bool was_active) {
  // Let go of the page before Chrome destroys it or moves it to another
  // window.
  if (was_active && web_view_->GetWebContents() == contents) {
    web_view_->SetWebContents(nullptr);
  }
}

gfx::Size JaalBrowserWindow::GetContentsSize() const {
  return web_view_->size();
}

void JaalBrowserWindow::SetContentsSize(const gfx::Size& size) {
  gfx::Rect bounds = GetBounds();
  bounds.set_size(bounds.size() + size - GetContentsSize());
  SetBounds(bounds);
}

autofill::AutofillBubbleHandler* JaalBrowserWindow::GetAutofillBubbleHandler() {
  return autofill_bubble_handler_.get();
}

LocationBar* JaalBrowserWindow::GetLocationBar() const {
  return location_bar_.get();
}

ui::AcceleratorProvider* JaalBrowserWindow::GetAcceleratorProvider() {
  return this;
}

bool JaalBrowserWindow::GetAcceleratorForCommandId(
    int command_id,
    ui::Accelerator* accelerator) const {
  return false;
}

PinnedToolbarActions* JaalBrowserWindow::GetPinnedToolbarActions() {
  return nullptr;
}

void JaalBrowserWindow::SetFocusToLocationBar(bool is_user_initiated) {
  NOTIMPLEMENTED_LOG_ONCE();
}

void JaalBrowserWindow::UpdateReloadStopState(bool is_loading, bool force) {}

void JaalBrowserWindow::UpdateToolbar(content::WebContents* contents) {}

bool JaalBrowserWindow::UpdateToolbarSecurityState() {
  return false;
}

void JaalBrowserWindow::UpdateCustomTabBarVisibility(bool visible,
                                                     bool animate) {}

void JaalBrowserWindow::ResetToolbarTabState(content::WebContents* contents) {}

void JaalBrowserWindow::FocusToolbar() {}

void JaalBrowserWindow::ToolbarSizeChanged(bool is_animating) {}

void JaalBrowserWindow::TabDraggingStatusChanged(bool is_dragging) {}

void JaalBrowserWindow::LinkOpeningFromGesture(
    WindowOpenDisposition disposition) {}

void JaalBrowserWindow::FocusAppMenu() {}

bool JaalBrowserWindow::IsTabStripEditable() const {
  return true;
}

void JaalBrowserWindow::DisableTabStripEditingForTesting() {}

bool JaalBrowserWindow::IsToolbarVisible() const {
  return false;
}

bool JaalBrowserWindow::IsToolbarShowing() const {
  return false;
}

bool JaalBrowserWindow::IsLocationBarVisible() const {
  return false;
}

void JaalBrowserWindow::ShowUpdateChromeDialog() {}

void JaalBrowserWindow::ShowIntentPickerBubble(
    std::vector<apps::IntentPickerAppInfo> app_info,
    bool show_stay_in_chrome,
    bool show_remember_selection,
    apps::IntentPickerBubbleType bubble_type,
    const std::optional<url::Origin>& initiating_origin,
    IntentPickerResponse callback) {
  NOTIMPLEMENTED_LOG_ONCE();
}

void JaalBrowserWindow::ShowBookmarkBubble(const GURL& url,
                                           bool already_bookmarked) {
  NOTIMPLEMENTED_LOG_ONCE();
}

ShowTranslateBubbleResult JaalBrowserWindow::ShowTranslateBubble(
    content::WebContents* contents,
    translate::TranslateStep step,
    const std::string& source_language,
    const std::string& target_language,
    translate::TranslateErrors error_type,
    bool is_user_gesture) {
  return ShowTranslateBubbleResult::kBrowserWindowNotValid;
}

DownloadBubbleUIController* JaalBrowserWindow::GetDownloadBubbleUIController() {
  return nullptr;
}

void JaalBrowserWindow::ConfirmBrowserCloseWithPendingDownloads(
    int download_count,
    UnloadController::DownloadCloseType dialog_type,
    base::OnceCallback<void(bool)> callback) {
  // Chrome asks when the profile's last window closes, or a quit closes
  // every window, while downloads run. The app asks the user; Webium's stub
  // never answered, which hung the quit. A second question replaces a first
  // one the app never answered, which then counts as "keep the window".
  if (close_with_downloads_callback_) {
    std::move(close_with_downloads_callback_).Run(false);
  }
  close_with_downloads_callback_ = std::move(callback);
  Engine::Get().OnCloseWithDownloads(this, download_count);
}

bool JaalBrowserWindow::AnswerCloseWithDownloads(bool close) {
  if (!close_with_downloads_callback_) {
    return false;
  }
  // The user chose to cancel them, so they end now, as the prompt says.
  // Chrome itself cancels running downloads only when the browser process
  // shuts down.
  if (close) {
    download::SimpleDownloadManager::DownloadVector items;
    browser_->GetProfile()->GetDownloadManager()->GetAllDownloads(&items);
    for (download::DownloadItem* item : items) {
      if (item->GetState() == download::DownloadItem::IN_PROGRESS) {
        item->Cancel(/*user_cancel=*/true);
      }
    }
  }
  // Posted: the answer closes the window, which hides the app's views, and
  // the app is inside its window_confirm_close call (docs/engine.md › The
  // C API, rule 2).
  base::SingleThreadTaskRunner::GetCurrentDefault()->PostTask(
      FROM_HERE,
      base::BindOnce(std::move(close_with_downloads_callback_), close));
  return true;
}

void JaalBrowserWindow::ShowAppMenu() {}

void JaalBrowserWindow::PreHandleDragUpdate(const content::DropData& drop_data,
                                            const gfx::PointF& point) {}

void JaalBrowserWindow::PreHandleDragExit() {}

void JaalBrowserWindow::HandleDragEnded() {}

content::KeyboardEventProcessingResult
JaalBrowserWindow::PreHandleKeyboardEvent(
    const input::NativeWebKeyboardEvent& event) {
  using Type = blink::WebInputEvent::Type;
  using Result = content::KeyboardEventProcessingResult;
  const auto type = event.GetType();
  const auto mods = event.GetModifiers();
  const uint32_t key = event.windows_key_code;
  if (base::TimeTicks::Now() < composer_input_until_) {
    if (type == Type::kChar && event.text[0] >= u' ' && event.text[0] != 0x7f) {
      const auto end = std::ranges::find(event.text, u'\0');
      std::u16string_view text(event.text.data(), end - event.text.begin());
      Engine::Get().OnComposerInput(this, base::UTF16ToUTF8(text), 0, mods);
      return Result::HANDLED;
    }
    if (type == Type::kRawKeyDown &&
        (key == ui::VKEY_BACK || key == ui::VKEY_RETURN ||
         key == ui::VKEY_ESCAPE)) {
      Engine::Get().OnComposerInput(this, {}, key, mods);
      return Result::HANDLED;
    }
  }
  // The app's reserved shortcuts never reach the page. Chrome's key path is
  // synchronous, so this is the one place the engine asks the app something
  // from the middle of Chrome's work (docs/engine.md › The C API, rule 2).
  if (type == Type::kRawKeyDown &&
      Engine::Get().OnPageKeyDown(this, key, mods, /*before_page=*/true)) {
    if (key == ui::VKEY_T && (mods & 0xFu) == JAAL_MOD_CTRL) {
      composer_input_until_ = base::TimeTicks::Now() + base::Seconds(1);
    }
    return Result::HANDLED;
  }
  return Result::NOT_HANDLED;
}

bool JaalBrowserWindow::HandleKeyboardEvent(
    const input::NativeWebKeyboardEvent& event) {
  // The page left this key alone. Extensions' shortcuts come first, as in
  // Chrome: named commands through the registry's accelerators (the
  // handler also swallows the character that follows a handled key), then
  // "open the extension's popup" shortcuts, such as 1Password's
  // Ctrl+Shift+X, which Chrome's toolbar runs and jaal runs here.
  if (unhandled_keyboard_event_handler_.HandleKeyboardEvent(
          event, widget_->GetFocusManager())) {
    return true;
  }
  if (event.GetType() == blink::WebInputEvent::Type::kRawKeyDown &&
      Engine::Get().RunExtensionActionShortcut(
          this, ui::GetAcceleratorFromNativeWebKeyboardEvent(event))) {
    return true;
  }
  // Then the app gets it.
  if (event.GetType() == blink::WebInputEvent::Type::kRawKeyDown) {
    Engine::Get().OnPageKeyDown(this, event.windows_key_code,
                                event.GetModifiers(), /*before_page=*/false);
  }
  return false;
}

std::unique_ptr<FindBar> JaalBrowserWindow::CreateFindBar() {
  // The find bar is the app's, on tab_find. Nothing in jaal runs Chrome's
  // find commands, which would ask for this.
  NOTIMPLEMENTED_LOG_ONCE();
  return nullptr;
}

web_modal::WebContentsModalDialogHost*
JaalBrowserWindow::GetWebContentsModalDialogHost() {
  return modal_dialog_host_.get();
}

web_modal::WebContentsModalDialogHost*
JaalBrowserWindow::GetWebContentsModalDialogHostFor(
    content::WebContents* web_contents) {
  return modal_dialog_host_.get();
}

void JaalBrowserWindow::ShowAvatarBubbleFromAvatarButton(
    bool is_source_accelerator) {}

void JaalBrowserWindow::MaybeShowProfileSwitchIPH() {}

void JaalBrowserWindow::MaybeShowSupervisedUserProfileSignInIPH() {}

void JaalBrowserWindow::ShowHatsDialog(
    const std::string& site_id,
    const std::optional<std::string>& hats_histogram_name,
    const std::optional<uint64_t> hats_survey_ukm_id,
    base::OnceClosure success_callback,
    base::OnceClosure failure_callback,
    const SurveyBitsData& product_specific_bits_data,
    const SurveyStringData& product_specific_string_data) {
  std::move(failure_callback).Run();
}

ExclusiveAccessContext* JaalBrowserWindow::GetExclusiveAccessContext() {
  return this;
}

std::string JaalBrowserWindow::GetWorkspace() const {
  return std::string();
}

bool JaalBrowserWindow::IsVisibleOnAllWorkspaces() const {
  return false;
}

void JaalBrowserWindow::ShowEmojiPanel() {
  widget_->ShowEmojiPanel();
}

std::unique_ptr<content::EyeDropper> JaalBrowserWindow::OpenEyeDropper(
    content::RenderFrameHost* frame,
    content::EyeDropperListener* listener) {
  NOTIMPLEMENTED_LOG_ONCE();
  return nullptr;
}

void JaalBrowserWindow::ShowCaretBrowsingDialog() {}

void JaalBrowserWindow::CreateTabSearchBubble() {}

void JaalBrowserWindow::CloseTabSearchBubble() {}

void JaalBrowserWindow::ShowIncognitoClearBrowsingDataDialog() {}

void JaalBrowserWindow::ShowIncognitoHistoryDisclaimerDialog() {}

bool JaalBrowserWindow::IsUnframedModeEnabled() const {
  return false;
}

bool JaalBrowserWindow::GetCanResize() {
  return widget_delegate_->CanResize();
}

ui::mojom::WindowShowState JaalBrowserWindow::GetWindowShowState() const {
  if (IsMaximized()) {
    return ui::mojom::WindowShowState::kMaximized;
  }
  if (IsMinimized()) {
    return ui::mojom::WindowShowState::kMinimized;
  }
  if (IsFullscreen()) {
    return ui::mojom::WindowShowState::kFullscreen;
  }
  return ui::mojom::WindowShowState::kDefault;
}

void JaalBrowserWindow::ShowChromeLabs() {}

BrowserView* JaalBrowserWindow::AsBrowserView() {
  return nullptr;
}

gfx::Rect JaalBrowserWindow::GetBounds() const {
  return widget_->GetWindowBoundsInScreen();
}

bool JaalBrowserWindow::IsMaximized() const {
  return widget_->IsMaximized();
}

bool JaalBrowserWindow::IsMinimized() const {
  return widget_->IsMinimized();
}

bool JaalBrowserWindow::IsFullscreen() const {
  return widget_->IsFullscreen();
}

gfx::Rect JaalBrowserWindow::GetRestoredBounds() const {
  return widget_->GetRestoredBounds();
}

ui::mojom::WindowShowState JaalBrowserWindow::GetRestoredState() const {
  return IsMaximized() ? ui::mojom::WindowShowState::kMaximized
                       : ui::mojom::WindowShowState::kDefault;
}

void JaalBrowserWindow::Maximize() {
  widget_->Maximize();
}

void JaalBrowserWindow::Minimize() {
  widget_->Minimize();
}

void JaalBrowserWindow::Restore() {
  widget_->Restore();
}

Profile* JaalBrowserWindow::GetProfile() {
  return browser_->GetProfile();
}

// Fullscreen follows WebUIBrowserExclusiveAccessContext, without its exit
// notice bubble; the app shows that notice (M6).
void JaalBrowserWindow::EnterFullscreen(
    const url::Origin& origin,
    ExclusiveAccessBubbleType bubble_type,
    FullscreenTabParams fullscreen_tab_params) {
  if (IsFullscreen() &&
      fullscreen_tab_params.display_id == display::kInvalidDisplayId) {
    return;
  }
  ProcessFullscreen(true);
}

void JaalBrowserWindow::ExitFullscreen() {
  if (BrowserWindowFullscreenController::From(browser_)->IsForceFullscreen()) {
    return;
  }
  if (!IsFullscreen()) {
    return;
  }
  ProcessFullscreen(false);
}

void JaalBrowserWindow::ProcessFullscreen(bool fullscreen) {
  widget_->SetFullscreen(fullscreen);
  if (auto* manager = ExclusiveAccessManager::From(browser_)) {
    manager->fullscreen_controller()->WindowFullscreenStateChanged();
  }
  Engine::Get().OnWindowStateChanged(this);
}

void JaalBrowserWindow::UpdateExclusiveAccessBubble(
    const ExclusiveAccessBubbleParams& params,
    ExclusiveAccessBubbleHideCallback first_hide_callback) {
  if (first_hide_callback) {
    std::move(first_hide_callback)
        .Run(ExclusiveAccessBubbleHideReason::kNotShown);
  }
}

bool JaalBrowserWindow::IsExclusiveAccessBubbleDisplayed() const {
  return false;
}

void JaalBrowserWindow::OnExclusiveAccessUserInput() {}

content::WebContents* JaalBrowserWindow::GetWebContentsForExclusiveAccess() {
  return browser_->GetTabStripModel()->GetActiveWebContents();
}

bool JaalBrowserWindow::CanUserEnterFullscreen() const {
  return true;
}

bool JaalBrowserWindow::CanUserExitFullscreen() const {
  return true;
}

void JaalBrowserWindow::OnWidgetBoundsChanged(views::Widget* widget,
                                              const gfx::Rect& new_bounds) {
  // Widget::Init() already reports a size, before the dialog host exists.
  if (modal_dialog_host_) {
    modal_dialog_host_->NotifyPositionRequiresUpdate();
    page_area_->RepositionPopups();
    Engine::Get().OnWindowStateChanged(this);
  }
}

void JaalBrowserWindow::OnWidgetActivationChanged(views::Widget* widget,
                                                  bool active) {
  if (modal_dialog_host_) {
    Engine::Get().OnWindowStateChanged(this);
  }
}

void JaalBrowserWindow::OnWidgetShowStateChanged(views::Widget* widget) {
  if (modal_dialog_host_) {
    Engine::Get().OnWindowStateChanged(this);
  }
}

}  // namespace jaal
