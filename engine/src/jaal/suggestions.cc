#include "jaal/suggestions.h"

#include <utility>
#include <vector>

#include "base/functional/bind.h"
#include "base/json/json_writer.h"
#include "base/strings/string_util.h"
#include "base/strings/utf_string_conversions.h"
#include "base/task/thread_pool.h"
#include "chrome/browser/autocomplete/chrome_autocomplete_provider_client.h"
#include "chrome/browser/autocomplete/chrome_autocomplete_scheme_classifier.h"
#include "chrome/browser/bookmarks/bookmark_model_factory.h"
#include "chrome/browser/history/history_service_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/browser/search_engines/template_url_service_factory.h"
#include "components/bookmarks/browser/bookmark_model.h"
#include "components/bookmarks/browser/bookmark_node.h"
#include "components/omnibox/browser/autocomplete_classifier.h"
#include "components/omnibox/browser/autocomplete_controller_config.h"
#include "components/omnibox/browser/autocomplete_enums.h"
#include "components/omnibox/browser/autocomplete_input.h"
#include "components/omnibox/browser/autocomplete_match.h"
#include "components/omnibox/browser/autocomplete_match_type.h"
#include "components/omnibox/browser/autocomplete_result.h"
#include "components/search_engines/template_url.h"
#include "components/search_engines/template_url_service.h"
#include "third_party/metrics_proto/omnibox_event.pb.h"

namespace jaal {

namespace {

const char* SuggestionKind(const AutocompleteMatch& match) {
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

void AddComposerPage(base::ListValue& pages, const GURL& url,
                     std::u16string_view title, const char* kind, int visits,
                     base::Time last_visit) {
  if (!url.SchemeIsHTTPOrHTTPS() || url.has_username() || url.has_password()) {
    return;
  }
  pages.Append(base::DictValue()
                   .Set("url", url.spec())
                   .Set("title", base::UTF16ToUTF8(title))
                   .Set("kind", kind)
                   .Set("visits", visits)
                   .Set("last_visit", last_visit.InSecondsFSinceUnixEpoch()));
}

std::string SerializeComposer(history::QueryResults results,
                              base::ListValue pages,
                              base::ListValue engines) {
  for (const auto& result : results) {
    AddComposerPage(pages, result.url(), result.title(), "history",
                    result.visit_count(), result.last_visit());
  }
  return base::WriteJson(base::DictValue()
                             .Set("pages", std::move(pages))
                             .Set("engines", std::move(engines)))
      .value_or("");
}

}  // namespace

WindowSuggestions::WindowSuggestions(
    Profile* profile,
    base::RepeatingClosure on_changed,
    base::RepeatingCallback<void(std::string)> on_catalog,
    base::RepeatingClosure on_history_cleared)
    : profile_(profile),
      on_changed_(std::move(on_changed)),
      on_catalog_(std::move(on_catalog)),
      on_history_cleared_(std::move(on_history_cleared)) {}

WindowSuggestions::~WindowSuggestions() {
  if (controller_) {
    controller_->RemoveObserver(this);
  }
}

void WindowSuggestions::Start(const std::string& text,
                              size_t cursor,
                              bool prevent_inline) {
  if (!controller_) {
    // Chrome's own providers, as chrome://omnibox configures them.
    controller_ = std::make_unique<AutocompleteController>(
        std::make_unique<ChromeAutocompleteProviderClient>(profile_),
        AutocompleteControllerConfig{
            .provider_types = AutocompleteClassifier::DefaultOmniboxProviders()});
    controller_->AddObserver(this);
  }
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
  if (controller_) {
    controller_->Stop(AutocompleteStopReason::kClobbered);
  }
}

base::DictValue WindowSuggestions::List() const {
  base::ListValue matches;
  if (!controller_) {
    return base::DictValue().Set("text", "").Set("done", true)
        .Set("matches", std::move(matches));
  }
  for (const AutocompleteMatch& match : controller_->result()) {
    matches.Append(
        base::DictValue()
            .Set("kind", SuggestionKind(match))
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

void WindowSuggestions::RefreshComposer() {
  if (composer_queries_.HasTrackedTasks()) {
    return;
  }
  ++composer_generation_;
  if (auto* templates = TemplateURLServiceFactory::GetForProfile(profile_);
      templates && !templates->loaded()) {
    templates_loaded_ = templates->RegisterOnLoadedCallback(base::BindOnce(
        &WindowSuggestions::RefreshComposer, weak_factory_.GetWeakPtr()));
    templates->Load();
  }
  auto* service = HistoryServiceFactory::GetForProfile(
      profile_, ServiceAccessType::IMPLICIT_ACCESS);
  if (!service) {
    PublishComposer(history::QueryResults());
    return;
  }
  if (!history_observation_.IsObserving()) {
    history_observation_.Observe(service);
  }
  history::QueryOptions options;
  options.max_count = 10000;
  service->QueryHistory(u"", options,
      base::BindOnce(&WindowSuggestions::PublishComposer,
                     weak_factory_.GetWeakPtr()), &composer_queries_);
}

void WindowSuggestions::OnHistoryDeletions(
    history::HistoryService* service, const history::DeletionInfo& deletion) {
  // DeleteURLs reports an invalid time range. Removing one page from the
  // Library's History shouldn't wipe everything the composer learned.
  if (!deletion.is_from_expiration() && deletion.time_range().IsValid()) {
    on_history_cleared_.Run();
  }
  composer_queries_.TryCancelAll();
  RefreshComposer();
}

void WindowSuggestions::HistoryServiceBeingDeleted(history::HistoryService*) {
  ++composer_generation_;
  history_observation_.Reset();
  composer_queries_.TryCancelAll();
}

void WindowSuggestions::PublishComposer(history::QueryResults results) {
  base::ListValue pages;
  if (auto* bookmarks = BookmarkModelFactory::GetForBrowserContext(profile_);
      bookmarks && bookmarks->loaded()) {
    std::vector<const bookmarks::BookmarkNode*> pending{bookmarks->root_node()};
    while (!pending.empty()) {
      const auto* node = pending.back();
      pending.pop_back();
      if (node->is_url()) {
        AddComposerPage(pages, node->url(), node->GetTitle(), "bookmark", 0,
                        node->date_added());
      }
      for (const auto& child : node->children()) {
        pending.push_back(child.get());
      }
    }
  }
  base::ListValue engines;
  if (auto* templates = TemplateURLServiceFactory::GetForProfile(profile_)) {
    constexpr char kMarker[] = "jaalcomposersearchterm";
    for (const auto& entry : templates->GetTemplateURLs()) {
      if (!entry->CanBeUsedForKeywordMatching() ||
          !entry->SupportsReplacement(templates->search_terms_data())) {
        continue;
      }
      const std::string expanded = entry->url_ref().ReplaceSearchTerms(
          TemplateURLRef::SearchTermsArgs(
              base::ASCIIToUTF16(std::string_view(kMarker))),
          templates->search_terms_data());
      const GURL url(expanded);
      if (!url.SchemeIsHTTPOrHTTPS() || url.has_username() ||
          url.has_password() || expanded.find(kMarker) == std::string::npos) {
        continue;
      }
      std::string pattern = expanded;
      base::ReplaceSubstringsAfterOffset(&pattern, 0, kMarker, "{searchTerms}");
      engines.Append(base::DictValue()
          .Set("keyword", base::UTF16ToUTF8(entry->keyword()))
          .Set("name", base::UTF16ToUTF8(entry->short_name()))
          .Set("home", url.GetWithEmptyPath().spec())
          .Set("template", pattern));
    }
  }
  // History can fill the entire catalog. Serialize its rows away from the
  // UI thread so a refresh can't delay a keystroke.
  base::ThreadPool::PostTaskAndReplyWithResult(
      FROM_HERE, {base::TaskPriority::USER_VISIBLE},
      base::BindOnce(&SerializeComposer, std::move(results), std::move(pages),
                     std::move(engines)),
      base::BindOnce(&WindowSuggestions::DeliverComposer,
                     weak_factory_.GetWeakPtr(), composer_generation_));
}

void WindowSuggestions::DeliverComposer(uint64_t generation, std::string json) {
  if (generation == composer_generation_ && !json.empty()) {
    on_catalog_.Run(std::move(json));
  }
}

}  // namespace jaal
