#ifndef JAAL_SUB_PROFILE_H_
#define JAAL_SUB_PROFILE_H_

#include "jaal/public/jaal_engine.h"

class Profile;

namespace content {
class BrowserContext;
}

namespace jaal {

// A sub-profile is an off-the-record profile of its own inside a regular one:
// an agent task's cookies and storage, kept apart from the user's and from
// every other task's, and gone when its last window closes. Saved passwords
// are the regular profile's.
bool IsSubProfile(content::BrowserContext* context);
// True for the user's private windows, which agents and the vault stay out of.
bool IsPrivateProfile(content::BrowserContext* context);
// Destroys `profile` once no window uses it. Other profiles are left alone.
void ReleaseSubProfile(Profile* profile);

jaal_status ApiSubProfileOpen(jaal_handle window, jaal_handle* out_window);
jaal_status ApiSubProfileClose(jaal_handle window);

}  // namespace jaal

#endif  // JAAL_SUB_PROFILE_H_
