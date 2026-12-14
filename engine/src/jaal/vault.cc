#include "jaal/vault.h"

#include <algorithm>
#include <initializer_list>
#include <map>
#include <memory>
#include <string_view>
#include <utility>
#include <vector>

#include "base/barrier_closure.h"
#include "base/json/json_writer.h"
#include "base/strings/string_number_conversions.h"
#include "base/strings/string_util.h"
#include "base/strings/utf_string_conversions.h"
#include "base/supports_user_data.h"
#include "base/task/sequenced_task_runner.h"
#include "chrome/browser/device_reauth/chrome_device_authenticator_factory.h"
#include "chrome/browser/password_manager/chrome_password_manager_client.h"
#include "chrome/browser/password_manager/factories/account_password_store_factory.h"
#include "chrome/browser/password_manager/factories/profile_password_store_factory.h"
#include "chrome/browser/profiles/profile.h"
#include "chrome/common/chrome_isolated_world_ids.h"
#include "components/autofill/core/common/form_field_data.h"
#include "components/back_forward_cache/back_forward_cache_disable.h"
#include "components/device_reauth/device_authenticator.h"
#include "components/keyed_service/core/service_access_type.h"
#include "components/password_manager/content/browser/content_password_manager_driver.h"
#include "components/password_manager/core/browser/actor_login/actor_login_frame_util.h"
#include "components/password_manager/core/browser/form_fetcher.h"
#include "components/password_manager/core/browser/password_form.h"
#include "components/password_manager/core/browser/password_form_cache.h"
#include "components/password_manager/core/browser/password_form_manager.h"
#include "components/password_manager/core/browser/password_manager_client.h"
#include "components/password_manager/core/browser/password_manager_interface.h"
#include "components/password_manager/core/browser/password_manager_util.h"
#include "components/password_manager/core/browser/password_store/password_store_consumer.h"
#include "components/password_manager/core/browser/password_store/password_store_interface.h"
#include "components/password_manager/core/browser/password_store/stored_credential.h"
#include "content/public/browser/back_forward_cache.h"
#include "content/public/browser/render_frame_host.h"
#include "content/public/browser/web_contents.h"
#include "crypto/sha2.h"
#include "services/network/public/cpp/is_potentially_trustworthy.h"

namespace jaal {

namespace {

using password_manager::PasswordFormManager;
using password_manager::StoredCredential;

// How long a submit may take to show its result, checked once a second.
constexpr int kChecks = 10;

// An opaque id that stays the same for a login across calls and restarts.
std::string AccountId(const std::string& realm, const std::u16string& username) {
  const std::string hash =
      crypto::SHA256HashString(realm + '\n' + base::UTF16ToUTF8(username));
  return base::ToLowerASCII(base::HexEncode(std::string_view(hash).substr(0, 12)));
}

// Only logins for a web origin, never federated, blocked or PSL/grouped
// matches, as in actor login (actor_login_credential_filler.cc:366-412).
bool MayFill(const StoredCredential& login) {
  if (login.blocked_by_user || login.federation_origin.IsValid() ||
      login.scheme != password_manager::PasswordForm::Scheme::kHtml) {
    return false;
  }
  const auto match = password_manager_util::GetMatchType(login);
  return match == password_manager_util::GetLoginMatchType::kExact ||
         match == password_manager_util::GetLoginMatchType::kAffiliated;
}

std::string Label(const GURL& url) {
  std::string host(url.host());
  if (base::StartsWith(host, "www.")) {
    host.erase(0, 4);
  }
  return host;
}

// The profile's lock and its logins for Settings. Lives on the Profile, so
// it ends with it.
class VaultProfile : public base::SupportsUserData::Data,
                     public password_manager::PasswordStoreConsumer {
 public:
  static VaultProfile& For(Profile* profile) {
    static const char kKey[] = "jaal-vault";
    auto* data = static_cast<VaultProfile*>(profile->GetUserData(kKey));
    if (!data) {
      auto owned = std::make_unique<VaultProfile>(profile);
      data = owned.get();
      profile->SetUserData(kKey, std::move(owned));
    }
    return *data;
  }

  explicit VaultProfile(Profile* profile) : profile_(profile) {}

  bool locked = false;
  std::unique_ptr<device_reauth::DeviceAuthenticator> authenticator;

  jaal_status List(std::string& json) {
    Load();
    if (!loaded_) {
      return JAAL_ERR_CANCELLED;
    }
    base::ListValue list;
    for (const auto& [id, login] : logins_) {
      list.Append(login.Clone());
    }
    json = base::WriteJson(list).value_or("[]");
    return JAAL_OK;
  }

 private:
  void Load() {
    if (pending_) {
      return;
    }
    next_.clear();
    std::vector<scoped_refptr<password_manager::PasswordStoreInterface>> stores = {
        ProfilePasswordStoreFactory::GetForProfile(
            profile_, ServiceAccessType::EXPLICIT_ACCESS),
        AccountPasswordStoreFactory::GetForProfile(
            profile_, ServiceAccessType::EXPLICIT_ACCESS)};
    for (const auto& store : stores) {
      if (store) {
        ++pending_;
        store->GetAutofillableLogins(weak_factory_.GetWeakPtr());
      }
    }
    loaded_ = loaded_ || pending_ == 0;
  }

  // password_manager::PasswordStoreConsumer:
  void OnGetPasswordStoreResultsOrErrorFrom(
      password_manager::PasswordStoreInterface* store,
      base::expected<std::vector<StoredCredential>,
                     password_manager::PasswordStoreBackendError> results)
      override {
    if (results.has_value()) {
      for (const auto& login : *results) {
        const GURL url(login.signon_realm);
        if (login.blocked_by_user || login.federation_origin.IsValid() ||
            !url.SchemeIsHTTPOrHTTPS()) {
          continue;
        }
        const std::string id =
            AccountId(login.signon_realm, login.username_value);
        next_.insert_or_assign(
            id, base::DictValue()
                    .Set("id", id)
                    .Set("origin", url::Origin::Create(url).Serialize())
                    .Set("username", base::UTF16ToUTF8(login.username_value))
                    .Set("label", Label(url)));
      }
    }
    if (--pending_ == 0) {
      logins_ = std::move(next_);
      loaded_ = true;
    }
  }

  raw_ptr<Profile> profile_;
  int pending_ = 0;
  bool loaded_ = false;
  std::map<std::string, base::DictValue> logins_;
  std::map<std::string, base::DictValue> next_;
  base::WeakPtrFactory<VaultProfile> weak_factory_{this};
};

// Clicks the filled form's submit button, or submits the form. Runs in
// Chrome's isolated world, so the page's scripts can't see or fake it. It
// reads which fields hold text, never the text.
constexpr char16_t kSubmit[] = uR"((() => {
  const inputs = [...document.querySelectorAll('input')];
  const field = inputs.find(e => e.type === 'password' && e.value) ||
      inputs.find(e => e.value &&
          /user|email|login|account/i.test(e.autocomplete + e.name + e.id + e.type));
  if (!field) return 'none';
  const form = field.form || field.closest('form');
  let scope = form || field.parentElement;
  for (let up = 0; !form && scope && up < 4 &&
       !scope.querySelector('button,input[type=submit]'); up++) {
    scope = scope.parentElement;
  }
  const button = scope && scope.querySelector(
      'button[type=submit],input[type=submit],button:not([type])');
  if (button) { button.click(); return 'clicked'; }
  if (form) { form.requestSubmit(); return 'submitted'; }
  return 'none';
})())";

// What the page shows after a submit.
constexpr char16_t kInspect[] = uR"((() => {
  const shown = e => e.getClientRects().length > 0;
  const any = selector => [...document.querySelectorAll(selector)].some(shown);
  if (any('input[autocomplete~="one-time-code"]')) return 'code';
  if (any('iframe[src*="recaptcha"],iframe[src*="hcaptcha"],' +
          'iframe[src*="challenges.cloudflare.com"]')) return 'captcha';
  if (any('input[type=password]')) return 'form';
  return 'gone';
})())";

}  // namespace

WEB_CONTENTS_USER_DATA_KEY_IMPL(VaultTab);

VaultTab::VaultTab(content::WebContents* contents)
    : content::WebContentsUserData<VaultTab>(*contents),
      content::WebContentsObserver(contents) {}

VaultTab::~VaultTab() = default;

// static
bool VaultTab::IsSealed(content::WebContents* contents) {
  const auto* tab = contents ? FromWebContents(contents) : nullptr;
  return tab && tab->sealed_;
}

void VaultTab::SetSealEvent(SealEvent event) {
  seal_event_ = std::move(event);
}

url::Origin VaultTab::MainOrigin() const {
  return web_contents()->GetPrimaryMainFrame()->GetLastCommittedOrigin();
}

PasswordFormManager* VaultTab::SignInForm(const url::Origin& main_origin) const {
  auto* client =
      ChromePasswordManagerClient::FromWebContents(web_contents());
  if (!client || !client->GetPasswordManager()) {
    return nullptr;
  }
  auto* cache = client->GetPasswordManager()->GetPasswordFormCache();
  if (!cache) {
    return nullptr;
  }
  PasswordFormManager* found = nullptr;
  for (const auto& manager : cache->GetFormManagers()) {
    const auto* form = manager->GetParsedObservedForm();
    if (!manager->GetDriver() || !form ||
        !actor_login::IsValidFrameAndOriginToFill(manager->GetDriver().get(),
                                                  main_origin)) {
      continue;
    }
    // A sign-in form, or the first step of a username-first one. Sign-up and
    // change-password forms never get a saved password.
    const bool sign_in = form->IsLikelyLoginForm() || form->IsSingleUsername();
    if (!sign_in) {
      continue;
    }
    if (!found || (manager->GetDriver()->IsInPrimaryMainFrame() &&
                   !found->GetDriver()->IsInPrimaryMainFrame())) {
      found = manager.get();
    }
  }
  return found;
}

jaal_status VaultTab::ListAccounts(std::string& json) {
  const url::Origin origin = MainOrigin();
  auto result = base::DictValue()
                    .Set("origin", origin.Serialize())
                    .Set("form", false)
                    .Set("accounts", base::ListValue());
  auto* manager = network::IsOriginPotentiallyTrustworthy(origin)
                      ? SignInForm(origin)
                      : nullptr;
  if (manager) {
    if (manager->GetFormFetcher()->GetState() ==
        password_manager::FormFetcher::State::WAITING) {
      return JAAL_ERR_CANCELLED;
    }
    const auto* form = manager->GetParsedObservedForm();
    result.Set("form", true);
    if (manager->GetDriver()->IsInPrimaryMainFrame()) {
      for (const auto& field : form->form_data.fields()) {
        if (field.renderer_id() == form->username_element_renderer_id ||
            field.renderer_id() == form->password_element_renderer_id) {
          const auto& box = field.bounds();
          result.Set("field", base::DictValue()
                                  .Set("x", box.x())
                                  .Set("y", box.y())
                                  .Set("width", box.width())
                                  .Set("height", box.height()));
          break;
        }
      }
    }
    base::ListValue accounts;
    for (const auto& login : manager->GetBestMatches()) {
      if (!MayFill(login)) {
        continue;
      }
      const GURL realm(login.signon_realm);
      accounts.Append(
          base::DictValue()
              .Set("id", AccountId(login.signon_realm, login.username_value))
              .Set("username", base::UTF16ToUTF8(login.username_value))
              .Set("label", login.display_name.empty()
                                ? Label(realm)
                                : base::UTF16ToUTF8(login.display_name))
              .Set("source", "jaal"));
    }
    result.Set("accounts", std::move(accounts));
  }
  listed_ = origin;
  json = base::WriteJson(result).value_or("{}");
  return JAAL_OK;
}

jaal_status VaultTab::Fill(std::string_view account_id, bool submit, Reply reply) {
  if (reply_) {
    return JAAL_ERR_INVALID;
  }
  reply_ = std::move(reply);
  const url::Origin origin = MainOrigin();
  // The page moved since the user saw the picker: fill nothing.
  if (listed_.opaque() || origin != listed_ ||
      !network::IsOriginPotentiallyTrustworthy(origin)) {
    Answer("wrong_site");
    return JAAL_OK;
  }
  auto* manager = SignInForm(origin);
  if (!manager) {
    Answer("no_signin_form");
    return JAAL_OK;
  }
  const StoredCredential* chosen = nullptr;
  for (const auto& login : manager->GetBestMatches()) {
    if (MayFill(login) &&
        AccountId(login.signon_realm, login.username_value) == account_id) {
      chosen = &login;
      break;
    }
  }
  if (!chosen) {
    Answer("no_account");
    return JAAL_OK;
  }
  auto* driver = static_cast<password_manager::ContentPasswordManagerDriver*>(
      manager->GetDriver().get());
  const auto frame = driver->render_frame_host()->GetGlobalId();
  const auto* form = manager->GetParsedObservedForm();
  std::vector<std::pair<autofill::FieldRendererId, std::u16string>> values;
  if (!form->username_element_renderer_id.is_null()) {
    values.emplace_back(form->username_element_renderer_id,
                        chosen->username_value);
  }
  if (!form->password_element_renderer_id.is_null()) {
    values.emplace_back(form->password_element_renderer_id,
                        chosen->password_value.value());
  }
  if (values.empty()) {
    Answer("no_signin_form");
    return JAAL_OK;
  }
  any_filled_ = false;
  Seal(true);
  auto done = base::BarrierClosure(
      values.size(), base::BindOnce(&VaultTab::FillDone,
                                    weak_factory_.GetWeakPtr(), frame, submit));
  for (auto& [field, value] : values) {
    driver->FillField(
        field, value, autofill::FieldPropertiesFlags::kAutofilledActorLogin,
        base::BindOnce(&VaultTab::Filling, weak_factory_.GetWeakPtr(), frame,
                       field)
            .Then(done));
  }
  return JAAL_OK;
}

void VaultTab::Filling(content::GlobalRenderFrameHostId frame,
                       autofill::FieldRendererId field,
                       bool success) {
  if (success) {
    any_filled_ = true;
    filled_.push_back({frame, field});
  }
}

void VaultTab::FillDone(content::GlobalRenderFrameHostId frame, bool submit) {
  if (!any_filled_) {
    Answer("no_signin_form");
    return;
  }
  auto* host = content::RenderFrameHost::FromID(frame);
  if (!submit || !host) {
    Answer("filled");
    return;
  }
  host->ExecuteJavaScriptInIsolatedWorld(
      kSubmit,
      base::BindOnce(&VaultTab::Submitted, weak_factory_.GetWeakPtr()),
      ISOLATED_WORLD_ID_CHROME_INTERNAL);
}

void VaultTab::Submitted(base::Value result) {
  if (!result.is_string() || result.GetString() == "none") {
    Answer("filled");
    return;
  }
  navigated_ = false;
  checks_ = 0;
  check_timer_.Start(FROM_HERE, base::Seconds(1),
                     base::BindRepeating(&VaultTab::Check,
                                         weak_factory_.GetWeakPtr()));
}

void VaultTab::Check() {
  if (!reply_) {
    check_timer_.Stop();
    return;
  }
  ++checks_;
  if (web_contents()->IsLoading() && checks_ < kChecks) {
    return;
  }
  web_contents()->GetPrimaryMainFrame()->ExecuteJavaScriptInIsolatedWorld(
      kInspect, base::BindOnce(&VaultTab::Checked, weak_factory_.GetWeakPtr()),
      ISOLATED_WORLD_ID_CHROME_INTERNAL);
}

void VaultTab::Checked(base::Value result) {
  if (!reply_) {
    return;
  }
  const std::string seen = result.is_string() ? result.GetString() : "form";
  if (seen == "code") {
    Answer("needs_code");
  } else if (seen == "captcha") {
    Answer("needs_user");
  } else if (seen == "gone") {
    Answer("signed_in");
  } else if (checks_ >= kChecks) {
    // The form is still there: it came back after a load, or the page never
    // said either way.
    Answer(navigated_ ? "needs_user" : "filled");
  }
}

jaal_status VaultTab::Clear() {
  for (const auto& filled : filled_) {
    auto* host = content::RenderFrameHost::FromID(filled.frame);
    auto* driver =
        host ? password_manager::ContentPasswordManagerDriver::
                   GetForRenderFrameHost(host)
             : nullptr;
    if (driver) {
      driver->FillField(filled.field, std::u16string(),
                        autofill::FieldPropertiesFlags::kAutofilledActorLogin,
                        base::DoNothing());
    }
  }
  filled_.clear();
  return JAAL_OK;
}

void VaultTab::Seal(bool sealed) {
  if (sealed_ == sealed) {
    return;
  }
  sealed_ = sealed;
  if (sealed) {
    // Back would restore the filled page from the back/forward cache, and
    // PrimaryPageChanged unseals on the way back. Without the cache, Back
    // loads the form again, empty.
    content::BackForwardCache::DisableForRenderFrameHost(
        web_contents()->GetPrimaryMainFrame(),
        back_forward_cache::DisabledReason(
            back_forward_cache::DisabledReasonId::kUnknown, "jaal vault fill"));
  }
  if (seal_event_) {
    seal_event_.Run(sealed);
  }
}

void VaultTab::Answer(std::string_view status) {
  check_timer_.Stop();
  if (reply_) {
    std::move(reply_).Run(status);
  }
}

void VaultTab::PrimaryPageChanged(content::Page& page) {
  navigated_ = true;
  filled_.clear();
  listed_ = url::Origin();
  Seal(false);
}

void VaultTab::WebContentsDestroyed() {
  Answer("needs_user");
}

namespace {

// A name's lowercase ASCII words, so "pin" doesn't match "Shipping". A
// capital after a lowercase letter starts a word ("otpCode"), and trailing
// digits go ("Password2").
std::vector<std::string> NameWords(std::string_view name) {
  std::vector<std::string> words;
  std::string word;
  char previous = 0;
  const auto end_word = [&] {
    const size_t letters = word.find_last_not_of("0123456789");
    if (letters != std::string::npos && base::IsAsciiAlpha(word[letters])) {
      word.resize(letters + 1);
    }
    words.push_back(std::move(word));
    word.clear();
  };
  for (size_t i = 0; i < name.size(); ++i) {
    const char c = name[i];
    const char next = i + 1 < name.size() ? name[i + 1] : 0;
    // "otpCode", and "OTPCode" before the "C" that starts a lowercase run.
    if (!word.empty() && base::IsAsciiUpper(c) &&
        (base::IsAsciiLower(previous) ||
         (base::IsAsciiUpper(previous) && base::IsAsciiLower(next)))) {
      end_word();
    }
    previous = c;
    if (base::IsAsciiAlpha(c) || base::IsAsciiDigit(c)) {
      word += base::ToLowerASCII(c);
    } else if (!word.empty()) {
      end_word();
    }
  }
  if (!word.empty()) {
    end_word();
  }
  return words;
}

// 13 to 19 digits, spaces or dashes between, passing the Luhn check, as a
// card number does.
bool LooksLikeCardNumber(std::string_view value) {
  int sum = 0;
  int digits = 0;
  for (auto it = value.rbegin(); it != value.rend(); ++it) {
    if (*it == ' ' || *it == '-') {
      continue;
    }
    if (!base::IsAsciiDigit(*it)) {
      return false;
    }
    int digit = *it - '0';
    if (digits++ % 2 == 1) {
      digit = digit * 2 > 9 ? digit * 2 - 9 : digit * 2;
    }
    sum += digit;
  }
  return digits >= 13 && digits <= 19 && sum % 10 == 0;
}

}  // namespace

bool IsTextFieldRole(std::string_view role) {
  return role == "textbox" || role == "searchbox" || role == "spinbutton" ||
         role == "combobox";
}

bool IsSecretField(const base::DictValue& node) {
  const std::string* role = node.FindString("role");
  if (!role || !IsTextFieldRole(*role)) {
    return false;
  }
  const std::string* value = node.FindString("value");
  if (value && !value->empty() &&
      value->find_first_not_of("\xE2\x80\xA2*") == std::string::npos) {
    return true;
  }
  const std::string* name = node.FindString("name");
  const std::vector<std::string> words =
      NameWords(name ? *name : std::string_view());
  const auto has = [&words](std::initializer_list<std::string_view> phrase) {
    return std::ranges::search(words, phrase).begin() != words.end();
  };
  for (const std::string_view word :
       {"password", "passwords", "passcode", "otp", "pin", "2fa", "mfa", "cvc",
        "cvv", "csc"}) {
    if (has({word})) {
      return true;
    }
  }
  // "One-time login code" yes, "One-time donation" no.
  if ((has({"one", "time"}) &&
       (has({"code"}) || has({"password"}) || has({"passcode"}))) ||
      has({"verification", "code"}) ||
      has({"security", "code"}) || has({"card", "number"})) {
    return true;
  }
  // Usernames, emails and phone numbers stay readable.
  for (const std::string_view word :
       {"user", "username", "email", "phone", "mobile", "tel"}) {
    if (has({word})) {
      return false;
    }
  }
  return value && LooksLikeCardNumber(*value);
}

bool VaultLocked(Profile* profile) {
  return VaultProfile::For(profile).locked;
}

void VaultSetLocked(Profile* profile, bool locked) {
  VaultProfile::For(profile).locked = locked;
}

jaal_status VaultListLogins(Profile* profile, std::string& json) {
  return VaultProfile::For(profile).List(json);
}

jaal_status VaultAuthenticate(Profile* profile,
                              gfx::NativeWindow window,
                              std::u16string reason,
                              base::OnceCallback<void(bool)> reply) {
  auto& vault = VaultProfile::For(profile);
  if (vault.authenticator) {
    return JAAL_ERR_INVALID;
  }
  auto authenticator = ChromeDeviceAuthenticatorFactory::GetForProfile(
      profile, window,
      device_reauth::DeviceAuthParams(
          base::TimeDelta(), device_reauth::DeviceAuthSource::kPasswordManager));
  if (!authenticator ||
      !authenticator->CanAuthenticateWithBiometricOrScreenLock()) {
    return JAAL_ERR_UNSUPPORTED;
  }
  vault.authenticator = std::move(authenticator);
  vault.authenticator->AuthenticateWithMessage(
      reason, base::BindOnce(
                  [](base::WeakPtr<Profile> profile,
                     base::OnceCallback<void(bool)> reply, bool confirmed) {
                    if (profile) {
                      auto& vault = VaultProfile::For(profile.get());
                      if (confirmed) {
                        vault.locked = false;
                      }
                      // The authenticator is still running this callback.
                      base::SequencedTaskRunner::GetCurrentDefault()->DeleteSoon(
                          FROM_HERE, std::move(vault.authenticator));
                    }
                    std::move(reply).Run(confirmed);
                  },
                  profile->GetWeakPtr(), std::move(reply)));
  return JAAL_OK;
}

}  // namespace jaal
