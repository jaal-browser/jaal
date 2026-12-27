// Copyright 2026 The Chromium Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef JAAL_FETCH_DETACH_POLICY_H_
#define JAAL_FETCH_DETACH_POLICY_H_

#include "content/common/content_export.h"

namespace url {
class Origin;
}

namespace content {

class BrowserContext;
class DevToolsAgentHostClient;
class DevToolsAgentHostImpl;

// Sets a native client's Fetch detach policy. Call on the UI thread before
// attaching. Clear the policy after detaching all sessions.
CONTENT_EXPORT void SetFailClosedFetchDetach(DevToolsAgentHostClient* client,
                                            bool enabled);

// One guard per profile and origin, which every guarded tab on that site
// shares (jaal::SiteWorkerGuard). Worker subresource factories consult this
// while their fail-closed Fetch session is being installed.
CONTENT_EXPORT bool BeginGuardingServiceWorkers(const BrowserContext* context,
                                                const url::Origin& origin);
CONTENT_EXPORT void EndGuardingServiceWorkers(const BrowserContext* context,
                                              const url::Origin& origin);
bool IsGuardedServiceWorkerOrigin(const BrowserContext* context,
                                  const url::Origin& origin);
bool ShouldBlockGuardedWorkerFactory(const BrowserContext* context,
                                     const url::Origin& origin,
                                     DevToolsAgentHostImpl* host);

}  // namespace content

#endif  // JAAL_FETCH_DETACH_POLICY_H_
