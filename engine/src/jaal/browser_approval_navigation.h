#ifndef JAAL_BROWSER_APPROVAL_NAVIGATION_H_
#define JAAL_BROWSER_APPROVAL_NAVIGATION_H_

#include <optional>
#include <string_view>

#include "base/values.h"

class GURL;
namespace url {
class Origin;
}

namespace content {
class NavigationThrottleRegistry;
}

namespace jaal {

void RegisterBrowserApprovalNavigation(
    content::NavigationThrottleRegistry& registry);
std::optional<base::DictValue> SummarizeApproval(std::string_view method,
                                                 const GURL& url,
                                                 const url::Origin& origin,
                                                 std::string_view body,
                                                 std::string_view content_type);

}  // namespace jaal

#endif  // JAAL_BROWSER_APPROVAL_NAVIGATION_H_
