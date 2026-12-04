#include "jaal/suggestions.h"

#include <utility>

#include "base/strings/utf_string_conversions.h"
#include "chrome/browser/autocomplete/chrome_autocomplete_provider_client.h"
#include "chrome/browser/autocomplete/chrome_autocomplete_scheme_classifier.h"
#include "chrome/browser/profiles/profile.h"
#include "components/omnibox/browser/autocomplete_classifier.h"
#include "components/omnibox/browser/autocomplete_controller_config.h"
#include "components/omnibox/browser/autocomplete_enums.h"
#include "components/omnibox/browser/autocomplete_input.h"
#include "components/omnibox/browser/autocomplete_match.h"
#include "components/omnibox/browser/autocomplete_match_type.h"
#include "components/omnibox/browser/autocomplete_result.h"
#include "third_party/metrics_proto/omnibox_event.pb.h"

namespace jaal {

namespace {

// The kind the app draws each match as, from Chrome's match type.
const char* KindOf(const AutocompleteMatch& match) {
  using Type = omnibox::AutocompleteMatchType;
  switch (match.type) {
    case Type::kUrlWhatYouTyped:
    case Type::kClipboardUrl:
      return "address";
    case Type::kHistoryUrl:
    case Type::kHistoryTitle:
    case Type::kHistoryBody:
    case Type::kHistoryKeyword:
    case Type::kHistoryCluster:
    case Type::kHistoryEmbeddings:
    case Type::kNavsuggest:
    case Type::kNavsuggestPersonalized:
    case Type::kTileNavsuggest:
    case Type::kTileMostVisitedSite:
      return "history";
    case Type::kBookmarkTitle:
      return "bookmark";
    case Type::kOpenTab:
      return "open_tab";
    case Type::kCalculator:
      return "answer";
    default:
      return AutocompleteMatch::IsSearchType(match.type) ? "search" : "other";
  }
}

}  // namespace

WindowSuggestions::WindowSuggestions(Profile* profile,
                                     base::RepeatingClosure on_changed)
    : profile_(profile), on_changed_(std::move(on_changed)) {
  // Chrome's own providers for the address bar, as chrome://omnibox makes
  // its controller. It reports to this object, not to the profile's
  // emitter, so nothing else sees jaal's queries.
  controller_ = std::make_unique<AutocompleteController>(
      std::make_unique<ChromeAutocompleteProviderClient>(profile_),
      AutocompleteControllerConfig{
          .provider_types = AutocompleteClassifier::DefaultOmniboxProviders()});
  controller_->AddObserver(this);
}

WindowSuggestions::~WindowSuggestions() {
  controller_->RemoveObserver(this);
}

void WindowSuggestions::Start(const std::string& text,
                              size_t cursor,
                              bool prevent_inline) {
  text_ = text;
  const std::u16string text16 = base::UTF8ToUTF16(text);
  // The app counts the cursor in UTF-8 bytes; Chrome in UTF-16 units.
  const size_t cursor16 =
      base::UTF8ToUTF16(text.substr(0, std::min(cursor, text.size()))).size();
  AutocompleteInput input(text16, cursor16,
                          metrics::OmniboxEventProto::OTHER,
                          ChromeAutocompleteSchemeClassifier(profile_));
  input.set_prevent_inline_autocomplete(prevent_inline);
  controller_->Start(input);
}

void WindowSuggestions::Stop() {
  text_.clear();
  controller_->Stop(AutocompleteStopReason::kClobbered);
}

base::DictValue WindowSuggestions::List() const {
  base::ListValue matches;
  for (const AutocompleteMatch& match : controller_->result()) {
    matches.Append(
        base::DictValue()
            .Set("kind", KindOf(match))
            .Set("type", omnibox::AutocompleteMatchTypeToString(match.type))
            .Set("contents", base::UTF16ToUTF8(match.contents))
            .Set("description", base::UTF16ToUTF8(match.description))
            .Set("url", match.destination_url.spec())
            .Set("fill", base::UTF16ToUTF8(match.fill_into_edit))
            .Set("inline", base::UTF16ToUTF8(match.inline_autocompletion))
            .Set("default", match.allowed_to_be_default_match)
            .Set("relevance", match.relevance)
            .Set("open_tab", match.has_tab_match.value_or(false)));
  }
  return base::DictValue()
      .Set("text", text_)
      .Set("done", controller_->done())
      .Set("matches", std::move(matches));
}

void WindowSuggestions::OnResultChanged(AutocompleteController* controller,
                                        bool default_match_changed) {
  on_changed_.Run();
}

}  // namespace jaal
