#ifndef JAAL_SUGGESTIONS_H_
#define JAAL_SUGGESTIONS_H_

#include <cstdint>
#include <memory>
#include <string>

#include "base/callback_list.h"
#include "base/functional/callback.h"
#include "base/memory/raw_ptr.h"
#include "base/memory/weak_ptr.h"
#include "base/scoped_observation.h"
#include "base/task/cancelable_task_tracker.h"
#include "base/values.h"
#include "components/history/core/browser/history_service.h"
#include "components/history/core/browser/history_service_observer.h"
#include "components/omnibox/browser/autocomplete_controller.h"

class Profile;

namespace jaal {

// One window's address-bar suggestions: Chrome's own AutocompleteController
// with Chrome's providers (history, bookmarks, open tabs, the default search
// engine's suggestions, the calculator), as chrome://omnibox makes one.
class WindowSuggestions : public AutocompleteController::Observer,
                          public history::HistoryServiceObserver {
 public:
  // `on_changed` runs each time the result changes.
  WindowSuggestions(Profile* profile,
                    base::RepeatingClosure on_changed,
                    base::RepeatingCallback<void(std::string)> on_catalog,
                    base::RepeatingClosure on_history_cleared);
  WindowSuggestions(const WindowSuggestions&) = delete;
  WindowSuggestions& operator=(const WindowSuggestions&) = delete;
  ~WindowSuggestions() override;

  // `text` and `cursor` in UTF-8; the cursor is a byte offset.
  void Start(const std::string& text, size_t cursor, bool prevent_inline);
  void Stop();
  // The suggestions as jaal_engine.h's suggestions_list describes them.
  base::DictValue List() const;
  void RefreshComposer();

 private:
  // AutocompleteController::Observer:
  void OnResultChanged(AutocompleteController* controller,
                       bool default_match_changed) override;
  void OnHistoryDeletions(history::HistoryService* service,
                          const history::DeletionInfo& deletion) override;
  void HistoryServiceBeingDeleted(history::HistoryService* service) override;
  void PublishComposer(history::QueryResults results);
  void DeliverComposer(uint64_t generation, std::string json);

  raw_ptr<Profile> profile_;
  base::RepeatingClosure on_changed_;
  base::RepeatingCallback<void(std::string)> on_catalog_;
  base::RepeatingClosure on_history_cleared_;
  std::unique_ptr<AutocompleteController> controller_;
  std::string text_;
  base::ScopedObservation<history::HistoryService,
                          history::HistoryServiceObserver>
      history_observation_{this};
  base::CancelableTaskTracker composer_queries_;
  base::CallbackListSubscription templates_loaded_;
  uint64_t composer_generation_ = 0;
  base::WeakPtrFactory<WindowSuggestions> weak_factory_{this};
};

}  // namespace jaal

#endif  // JAAL_SUGGESTIONS_H_
