// Copyright 2026 The Chromium Authors
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef JAAL_DOWNLOAD_HOLD_H_
#define JAAL_DOWNLOAD_HOLD_H_

#include "base/functional/callback_forward.h"
#include "content/common/content_export.h"

namespace download {
struct DownloadCreateInfo;
}

namespace content {

// content/browser/download/download_manager_impl.cc: asked about every new
// download once its response headers are in and before it has a file or a list
// entry. The body waits in its data pipe until `decide` runs. False drops the
// download. Null starts every download at once, as stock Chromium does.
using JaalHoldDownloadHook =
    void (*)(const download::DownloadCreateInfo& info,
             base::OnceCallback<void(bool allow)> decide);
CONTENT_EXPORT extern JaalHoldDownloadHook g_jaal_hold_download;

}  // namespace content

#endif  // JAAL_DOWNLOAD_HOLD_H_
