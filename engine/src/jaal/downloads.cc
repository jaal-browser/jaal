#include "jaal/downloads.h"

#include <algorithm>
#include <vector>

#include "base/files/file_path.h"
#include "chrome/browser/download/download_commands.h"
#include "chrome/browser/download/download_item_model.h"
#include "chrome/browser/profiles/profile.h"
#include "components/download/public/common/download_item.h"
#include "content/public/browser/download_item_utils.h"
#include "content/public/browser/download_manager.h"
#include "url/gurl.h"

namespace jaal {

namespace {

constexpr size_t kMaxRecentDownloads = 30;

const char* StateName(download::DownloadItem::DownloadState state) {
  switch (state) {
    case download::DownloadItem::IN_PROGRESS:
      return "in_progress";
    case download::DownloadItem::COMPLETE:
      return "complete";
    case download::DownloadItem::CANCELLED:
      return "cancelled";
    case download::DownloadItem::INTERRUPTED:
      return "interrupted";
    case download::DownloadItem::MAX_DOWNLOAD_STATE:
      break;
  }
  return "cancelled";
}

// Chrome's temporary and transient downloads include its own internal files.
bool IsUserDownloadWithName(const download::DownloadItem& item) {
  return !item.IsTemporary() && !item.IsTransient() &&
         !item.GetFileNameToReportUser().empty();
}

}  // namespace

ProfileDownloads::ProfileDownloads(Profile* profile,
                                   base::RepeatingClosure changed,
                                   base::RepeatingClosure started)
    : profile_(profile),
      changed_(std::move(changed)),
      started_(std::move(started)),
      notifier_(std::make_unique<download::AllDownloadItemNotifier>(
          profile->GetDownloadManager(),
          this)) {}

ProfileDownloads::~ProfileDownloads() = default;

base::ListValue ProfileDownloads::List() {
  download::SimpleDownloadManager::DownloadVector items;
  profile_->GetDownloadManager()->GetAllDownloads(&items);
  std::erase_if(items,
                [](const auto& item) { return !IsUserDownloadWithName(*item); });
  std::sort(items.begin(), items.end(), [](const auto& a, const auto& b) {
    return a->GetStartTime() > b->GetStartTime();
  });
  if (items.size() > kMaxRecentDownloads) {
    items.resize(kMaxRecentDownloads);
  }
  base::ListValue list;
  for (download::DownloadItem* item : items) {
    base::TimeDelta remaining;
    const bool knows_remaining = item->TimeRemaining(&remaining);
    const bool in_progress =
        item->GetState() == download::DownloadItem::IN_PROGRESS;
    list.Append(
        base::DictValue()
            // IDs count up per profile and stay well inside an int.
            .Set("id", static_cast<int>(item->GetId()))
            .Set("name", item->GetFileNameToReportUser().AsUTF8Unsafe())
            .Set("host", item->GetURL().host())
            .Set("state", StateName(item->GetState()))
            .Set("paused", item->IsPaused())
            .Set("received", static_cast<double>(item->GetReceivedBytes()))
            .Set("total", static_cast<double>(item->GetTotalBytes()))
            .Set("seconds_left",
                 in_progress && knows_remaining
                     ? static_cast<int>(remaining.InSeconds())
                     : -1)
            .Set("dangerous",
                 in_progress && (item->IsDangerous() || item->IsInsecure()))
            .Set("can_resume", item->CanResume())
            .Set("file_exists", !item->GetFileExternallyRemoved())
            // Where the file is or will be, so the UI can drag it out of
            // the browser as the file itself.
            .Set("path", item->GetTargetFilePath().AsUTF8Unsafe())
            .Set("started", item->GetStartTime().InSecondsFSinceUnixEpoch()));
  }
  return list;
}

bool ProfileDownloads::Act(uint32_t id, jaal_download_action action) {
  download::DownloadItem* item = profile_->GetDownloadManager()->GetDownload(id);
  if (!item || !IsUserDownloadWithName(*item)) {
    return false;
  }
  // Chrome's own commands, as its download bubble runs them: keeping or
  // discarding a dangerous file also tells Safe Browsing, and opening
  // records the open.
  DownloadItemModel model(item);
  DownloadCommands commands(model.GetWeakPtr());
  const bool in_progress =
      item->GetState() == download::DownloadItem::IN_PROGRESS;
  switch (action) {
    case JAAL_DOWNLOAD_OPEN:
      if (item->GetState() != download::DownloadItem::COMPLETE) {
        return false;
      }
      item->OpenDownload();
      return true;
    case JAAL_DOWNLOAD_SHOW_IN_FOLDER:
      if (item->GetState() != download::DownloadItem::COMPLETE) {
        return false;
      }
      commands.ExecuteCommand(DownloadCommands::SHOW_IN_FOLDER);
      return true;
    case JAAL_DOWNLOAD_CANCEL:
      if (!in_progress) {
        return false;
      }
      commands.ExecuteCommand(DownloadCommands::CANCEL);
      return true;
    case JAAL_DOWNLOAD_PAUSE:
      if (!in_progress || item->IsPaused()) {
        return false;
      }
      commands.ExecuteCommand(DownloadCommands::PAUSE);
      return true;
    case JAAL_DOWNLOAD_RESUME:
      if (!item->CanResume()) {
        return false;
      }
      commands.ExecuteCommand(DownloadCommands::RESUME);
      return true;
    case JAAL_DOWNLOAD_KEEP:
      if (!in_progress || !(item->IsDangerous() || item->IsInsecure())) {
        return false;
      }
      commands.ExecuteCommand(DownloadCommands::KEEP);
      return true;
    case JAAL_DOWNLOAD_DISCARD:
      if (!in_progress || !(item->IsDangerous() || item->IsInsecure())) {
        return false;
      }
      commands.ExecuteCommand(DownloadCommands::DISCARD);
      return true;
    case JAAL_DOWNLOAD_REMOVE:
      // Out of the list only; the file stays, as "Remove from list" does
      // in Chrome.
      if (in_progress) {
        return false;
      }
      item->Remove();
      return true;
  }
  return false;
}

void ProfileDownloads::OnDownloadCreated(content::DownloadManager* manager,
                                         download::DownloadItem* item) {
  // Downloads Chrome reads back from history arrive here too, already
  // finished (one in progress when the browser quit comes back
  // interrupted). Only a running one is new.
  if (item->GetState() == download::DownloadItem::IN_PROGRESS &&
      !item->IsTransient() && !item->IsTemporary()) {
    started_.Run();
  }
  changed_.Run();
}

void ProfileDownloads::OnDownloadUpdated(content::DownloadManager* manager,
                                         download::DownloadItem* item) {
  changed_.Run();
}

void ProfileDownloads::OnDownloadRemoved(content::DownloadManager* manager,
                                         download::DownloadItem* item) {
  changed_.Run();
}

}  // namespace jaal
