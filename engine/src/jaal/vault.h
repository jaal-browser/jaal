#ifndef JAAL_VAULT_H_
#define JAAL_VAULT_H_

#include <string>
#include <string_view>
#include <vector>

#include "base/functional/callback.h"
#include "base/memory/weak_ptr.h"
#include "base/timer/timer.h"
#include "base/values.h"
#include "components/autofill/core/common/unique_ids.h"
#include "content/public/browser/global_routing_id.h"
#include "content/public/browser/web_contents_observer.h"
#include "content/public/browser/web_contents_user_data.h"
#include "jaal/public/jaal_engine.h"
#include "ui/gfx/native_ui_types.h"
#include "url/origin.h"

class Profile;

namespace password_manager {
class PasswordFormManager;
}

namespace jaal {

// Agent sign-in for one tab (docs/engine.md "The vault"). jaal's own filler
// with actor login's origin rules: Chrome's ActorLoginService needs a client
// from a visibility-restricted target. Nothing here hands a secret out; the
// values go from the password store to the renderer and nowhere else.
class VaultTab : public content::WebContentsUserData<VaultTab>,
                 public content::WebContentsObserver {
 public:
  using SealEvent = base::RepeatingCallback<void(bool sealed)>;
  using Reply = base::OnceCallback<void(std::string_view status)>;

  // True from a fill until the primary page changes. The browser service
  // masks secret fields in its snapshot while this holds.
  static bool IsSealed(content::WebContents* contents);

  ~VaultTab() override;

  void SetSealEvent(SealEvent event);
  // {origin, form, field, accounts}, as vault_list_accounts documents.
  jaal_status ListAccounts(std::string& json);
  jaal_status Fill(std::string_view account_id, bool submit, Reply reply);
  jaal_status Clear();
  // Seals the tab for a value the caller fills itself (vault_fill_value).
  void SealForValue() { Seal(true); }
  bool sealed() const { return sealed_; }

 private:
  friend class content::WebContentsUserData<VaultTab>;
  explicit VaultTab(content::WebContents* contents);
  WEB_CONTENTS_USER_DATA_KEY_DECL();

  struct Filled {
    content::GlobalRenderFrameHostId frame;
    autofill::FieldRendererId field;
  };

  // content::WebContentsObserver:
  void PrimaryPageChanged(content::Page& page) override;
  void WebContentsDestroyed() override;

  url::Origin MainOrigin() const;
  password_manager::PasswordFormManager* SignInForm(
      const url::Origin& main_origin) const;
  void Seal(bool sealed);
  void Answer(std::string_view status);
  void Filling(content::GlobalRenderFrameHostId frame,
               autofill::FieldRendererId field,
               bool success);
  void FillDone(content::GlobalRenderFrameHostId frame, bool submit);
  void Submitted(base::Value result);
  void Check();
  void Checked(base::Value result);

  SealEvent seal_event_;
  bool sealed_ = false;
  url::Origin listed_;
  std::vector<Filled> filled_;
  bool any_filled_ = false;
  Reply reply_;
  bool navigated_ = false;
  int checks_ = 0;
  base::RepeatingTimer check_timer_;
  base::WeakPtrFactory<VaultTab> weak_factory_{this};
};

// The profile's half: the lock and the logins list for Settings.
bool VaultLocked(Profile* profile);
void VaultSetLocked(Profile* profile, bool locked);
// [{id, origin, username, label}]. JAAL_ERR_CANCELLED until the first load
// from the password stores finishes; each call starts a fresh load.
jaal_status VaultListLogins(Profile* profile, std::string& json);
// Windows Hello. Replies true when the user confirmed; answers
// JAAL_ERR_UNSUPPORTED when the system can't confirm anyone.
jaal_status VaultAuthenticate(Profile* profile,
                              gfx::NativeWindow window,
                              std::u16string reason,
                              base::OnceCallback<void(bool)> reply);

// A snapshot node that may hold a password, a one-time code or a card
// number: masked bullets in its value, a name with one of those words, or a
// value that passes the card check. Every snapshot masks these; the UI masks
// the vault's fields again while sealed (crates/jaal-ui/src/vault/seal.rs).
bool IsSecretField(const base::DictValue& node);
// The roles a one-time code or password can take: an <input> is a textbox,
// a searchbox, a spinbutton (type=number) or a combobox (list=).
bool IsTextFieldRole(std::string_view role);

// The call table's vault entries (engine_vault.cc).
jaal_status ApiVaultListAccounts(jaal_handle tab, uint64_t epoch, char* json,
                                 uint32_t json_size, uint32_t* out_size);
jaal_status ApiVaultListLogins(jaal_handle window, char* json,
                               uint32_t json_size, uint32_t* out_size);
jaal_status ApiVaultFill(jaal_handle tab, uint64_t epoch,
                         const char* account_id, uint8_t submit,
                         jaal_browser_reply reply, void* user_data);
jaal_status ApiVaultClear(jaal_handle tab, uint64_t epoch);
jaal_status ApiVaultFillValue(jaal_handle tab, uint64_t epoch, const char* ref,
                              const char* value, jaal_browser_reply reply,
                              void* user_data);
jaal_status ApiVaultSealState(jaal_handle tab, uint8_t* out_sealed);
jaal_status ApiVaultAuthenticate(jaal_handle window, const char* reason,
                                 jaal_browser_reply reply, void* user_data);
jaal_status ApiVaultLock(jaal_handle window);

}  // namespace jaal

#endif  // JAAL_VAULT_H_
