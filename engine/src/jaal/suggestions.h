#ifndef JAAL_SUGGESTIONS_H_
#define JAAL_SUGGESTIONS_H_

#include <memory>
#include <string>

#include "base/functional/callback.h"
#include "base/memory/raw_ptr.h"
#include "base/values.h"
#include "components/omnibox/browser/autocomplete_controller.h"

class Profile;

namespace jaal {

// One window's address-bar suggestions: Chrome's own AutocompleteController
// with Chrome's providers (history, bookmarks, open tabs, the default search
// engine's suggestions, the calculator), as chrome://omnibox makes one.
class WindowSuggestions : public AutocompleteController::Observer {
 public:
  // `on_changed` runs each time the result changes.
  WindowSuggestions(Profile* profile, base::RepeatingClosure on_changed);
  WindowSuggestions(const WindowSuggestions&) = delete;
  WindowSuggestions& operator=(const WindowSuggestions&) = delete;
  ~WindowSuggestions() override;

  // `text` and `cursor` in UTF-8; the cursor is a byte offset.
  void Start(const std::string& text, size_t cursor, bool prevent_inline);
  void Stop();
  // The suggestions as jaal_engine.h's suggestions_list describes them.
  base::DictValue List() const;

 private:
  // AutocompleteController::Observer:
  void OnResultChanged(AutocompleteController* controller,
                       bool default_match_changed) override;

  raw_ptr<Profile> profile_;
  base::RepeatingClosure on_changed_;
  std::unique_ptr<AutocompleteController> controller_;
  std::string text_;
};

}  // namespace jaal

#endif  // JAAL_SUGGESTIONS_H_
