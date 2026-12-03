#ifndef JAAL_DOWNLOADS_H_
#define JAAL_DOWNLOADS_H_

#include <memory>
#include <string>

#include "base/functional/callback.h"
#include "base/values.h"
#include "components/download/content/public/all_download_item_notifier.h"
#include "jaal/public/jaal_engine.h"

class Profile;

namespace jaal {

// The downloads of one profile, the way Chrome's download bubble sees them:
// every item the profile's download manager has, through
// AllDownloadItemNotifier. Chrome's own download UI hangs off BrowserView,
// which jaal doesn't have, so without this a download ran with nothing on
// screen, and a dangerous file waited forever for a choice no one saw.
class ProfileDownloads : public download::AllDownloadItemNotifier::Observer {
 public:
  // `changed` runs whenever something List() reports may have changed;
  // `started` when the user (or a page) starts a new download. Neither runs
  // synchronously from a call into this class.
  ProfileDownloads(Profile* profile,
                   base::RepeatingClosure changed,
                   base::RepeatingClosure started);
  ProfileDownloads(const ProfileDownloads&) = delete;
  ProfileDownloads& operator=(const ProfileDownloads&) = delete;
  ~ProfileDownloads() override;

  // The most recent downloads, newest first, as jaal_engine.h describes
  // them for downloads_list.
  base::ListValue List();

  // Runs `action` on the download with this ID. False when there is no
  // such download, or the action doesn't apply to it now.
  bool Act(uint32_t id, jaal_download_action action);

 private:
  // download::AllDownloadItemNotifier::Observer:
  void OnDownloadCreated(content::DownloadManager* manager,
                         download::DownloadItem* item) override;
  void OnDownloadUpdated(content::DownloadManager* manager,
                         download::DownloadItem* item) override;
  void OnDownloadRemoved(content::DownloadManager* manager,
                         download::DownloadItem* item) override;

  const raw_ptr<Profile> profile_;
  base::RepeatingClosure changed_;
  base::RepeatingClosure started_;
  std::unique_ptr<download::AllDownloadItemNotifier> notifier_;
};

}  // namespace jaal

#endif  // JAAL_DOWNLOADS_H_
