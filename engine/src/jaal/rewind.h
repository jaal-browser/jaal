#ifndef JAAL_REWIND_H_
#define JAAL_REWIND_H_

#include <string>
#include <vector>

#include "base/functional/callback_forward.h"
#include "jaal/public/jaal_engine.h"

namespace content {
class WebContents;
}

namespace jaal {

using RewindReply =
    base::OnceCallback<void(jaal_status, std::string, std::vector<uint8_t>)>;

jaal_status ReadRewindPage(content::WebContents* contents,
                           const char* expected_url,
                           uint32_t width,
                           jaal_handle opener,
                           RewindReply reply);

jaal_status ApiRewindReadPage(jaal_handle tab,
                              const char* url,
                              uint32_t width,
                              jaal_rewind_reply reply,
                              void* user_data);

}  // namespace jaal

#endif  // JAAL_REWIND_H_
