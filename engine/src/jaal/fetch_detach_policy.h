// Copyright 2026 The Chromium Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef JAAL_FETCH_DETACH_POLICY_H_
#define JAAL_FETCH_DETACH_POLICY_H_

#include "content/common/content_export.h"

namespace content {

class DevToolsAgentHostClient;

// Sets a native client's Fetch detach policy. Call on the UI thread before
// attaching. Clear the policy after detaching all sessions.
CONTENT_EXPORT void SetFailClosedFetchDetach(DevToolsAgentHostClient* client,
                                            bool enabled);

}  // namespace content

#endif  // JAAL_FETCH_DETACH_POLICY_H_
