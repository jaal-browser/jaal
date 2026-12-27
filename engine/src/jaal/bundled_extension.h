#ifndef JAAL_BUNDLED_EXTENSION_H_
#define JAAL_BUNDLED_EXTENSION_H_

#include <string_view>

// Chrome's extension code includes this with `// nogncheck`, so it holds only
// constants and inline checks.

namespace jaal {

// The built-in uBlock Origin, loaded as a component extension from
// <exe dir>/extensions/ublock. The id follows from the "key" ublock.ts writes
// into its manifest (engine/ublock.lock). It keeps none of the privileges
// Chrome gives its own component extensions (ublock-component.patch).
inline constexpr std::string_view kBundledExtensionId =
    "dhindpigkpnjfhnfogdkemddpnododag";
// The same id as a HashedExtensionId, uppercase hex. Chromium 156 hashes with
// SHA-1 or, behind a feature that is rolling out, SHA-256.
inline constexpr std::string_view kBundledExtensionHashedIdSha1 =
    "56EA33B74F91B42EB6E343336326BF0A78B62E1D";
inline constexpr std::string_view kBundledExtensionHashedIdSha256 =
    "F395D2ABC77E265FB5A821EFC1F11AB9382B1DED4F44E38C364C902E8AAC9F7A";

// Profile pref: whether the profile loads the built-in uBlock Origin.
inline constexpr char kAdblockEnabledPref[] = "jaal.adblock.enabled";

inline bool IsBundledExtension(std::string_view id) {
  return id == kBundledExtensionId;
}

inline bool IsBundledExtensionHash(std::string_view hashed_id) {
  return hashed_id == kBundledExtensionHashedIdSha1 ||
         hashed_id == kBundledExtensionHashedIdSha256;
}

}  // namespace jaal

#endif  // JAAL_BUNDLED_EXTENSION_H_
