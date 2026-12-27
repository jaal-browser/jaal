// The C API calls that change what a profile keeps about sites: autoplay
// exceptions and history.

#include <vector>

#include "base/command_line.h"
#include "chrome/browser/content_settings/host_content_settings_map_factory.h"
#include "chrome/browser/history/history_service_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/ui/browser_window/public/browser_window_interface.h"
#include "chrome/common/pref_names.h"
#include "components/content_settings/core/browser/host_content_settings_map.h"
#include "components/content_settings/core/common/content_settings.h"
#include "components/history/core/browser/history_service.h"
#include "components/history/core/common/pref_names.h"
#include "components/keyed_service/core/service_access_type.h"
#include "components/prefs/pref_service.h"
#include "content/public/browser/browser_thread.h"
#include "jaal/autoplay_flags.h"
#include "jaal/browser_window.h"
#include "jaal/engine.h"
#include "media/base/media_switches.h"
#include "third_party/blink/public/mojom/autoplay/autoplay.mojom.h"
#include "url/gurl.h"
#include "url/url_constants.h"

namespace jaal {

namespace {

bool HasAutoplayException(HostContentSettingsMap& settings, const GURL& url) {
  content_settings::SettingInfo info;
  return settings.GetContentSetting(url, url, ContentSettingsType::AUTOPLAY,
                                    &info) == CONTENT_SETTING_ALLOW &&
         !info.primary_pattern.MatchesAllHosts();
}

}  // namespace

int32_t AutoplayFlagsForNavigation(Profile* profile, const GURL& top_url) {
  // Preserve Chromium's explicit developer override used by the media check.
  if (base::CommandLine::ForCurrentProcess()->GetSwitchValueASCII(
          switches::kAutoplayPolicy) ==
      switches::autoplay::kNoUserGestureRequiredPolicy) {
    return blink::mojom::kAutoplayFlagNone;
  }
  if (!profile->GetPrefs()->GetBoolean(prefs::kBlockAutoplayEnabled)) {
    return blink::mojom::kAutoplayFlagNone;
  }

  // Keep browser pages and extension UI under their normal policy.
  if (!(top_url.SchemeIsHTTPOrHTTPS() || top_url.SchemeIsFile() ||
        top_url.SchemeIs(url::kDataScheme) || top_url.SchemeIsBlob())) {
    return blink::mojom::kAutoplayFlagNone;
  }
  auto* settings = HostContentSettingsMapFactory::GetForProfile(profile);
  if (settings && HasAutoplayException(*settings, top_url)) {
    return blink::mojom::kAutoplayFlagForceAllow;
  }
  return kAutoplayFlagRequirePageInteraction;
}

jaal_status Engine::GetSiteAutoplay(jaal_handle handle,
                                   const char* raw_url,
                                   uint8_t* out_allowed) {
  DCHECK_CURRENTLY_ON(content::BrowserThread::UI);
  GURL url(raw_url ? raw_url : "");
  if (!out_allowed || !url.SchemeIsHTTPOrHTTPS() || !url.is_valid()) {
    return JAAL_ERR_INVALID;
  }
  auto* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  auto* settings = HostContentSettingsMapFactory::GetForProfile(
      window->browser()->GetProfile());
  *out_allowed = HasAutoplayException(*settings, url);
  return JAAL_OK;
}

jaal_status Engine::SetSiteAutoplay(jaal_handle handle,
                                   const char* raw_url,
                                   uint8_t allowed) {
  DCHECK_CURRENTLY_ON(content::BrowserThread::UI);
  GURL url(raw_url ? raw_url : "");
  if (!url.SchemeIsHTTPOrHTTPS() || !url.is_valid()) {
    return JAAL_ERR_INVALID;
  }
  auto* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  auto* settings = HostContentSettingsMapFactory::GetForProfile(
      window->browser()->GetProfile());
  settings->SetContentSettingDefaultScope(
      url, url, ContentSettingsType::AUTOPLAY,
      allowed ? CONTENT_SETTING_ALLOW : CONTENT_SETTING_DEFAULT);
  return JAAL_OK;
}

jaal_status Engine::HistoryDeleteUrl(jaal_handle handle, const char* raw_url) {
  DCHECK_CURRENTLY_ON(content::BrowserThread::UI);
  GURL url(raw_url ? raw_url : "");
  if (!url.is_valid()) {
    return JAAL_ERR_INVALID;
  }
  auto* window = windows_.Get(handle);
  if (!window) {
    return JAAL_ERR_GONE;
  }
  Profile* profile = window->browser()->GetProfile();
  // A private profile keeps no history, and a policy can forbid deleting it,
  // as Chrome's history page also checks.
  if (profile->IsOffTheRecord() ||
      !profile->GetPrefs()->GetBoolean(prefs::kAllowDeletingBrowserHistory)) {
    return JAAL_ERR_DENIED;
  }
  auto* history = HistoryServiceFactory::GetForProfile(
      profile, ServiceAccessType::EXPLICIT_ACCESS);
  if (!history) {
    return JAAL_ERR_INTERNAL;
  }
  history->DeleteURLs(std::vector<GURL>{url});
  return JAAL_OK;
}

jaal_status ApiHistoryDeleteUrl(jaal_handle window, const char* url) {
  ScopedApiCall call;
  return Engine::Get().HistoryDeleteUrl(window, url);
}

}  // namespace jaal
