use jaal_engine::{Download, DownloadState};

pub const SHOWN: usize = 5;

/// A size as Chrome's download bubble writes it: "18 KB", "1.2 MB",
/// "240 MB".
pub fn size(bytes: f64) -> String {
    const KB: f64 = 1024.;
    const MB: f64 = KB * 1024.;
    const GB: f64 = MB * 1024.;
    let (value, unit) = if bytes < KB {
        return format!("{} B", bytes.max(0.) as u64);
    } else if bytes < MB {
        (bytes / KB, "KB")
    } else if bytes < GB {
        (bytes / MB, "MB")
    } else {
        (bytes / GB, "GB")
    };
    // One decimal below 10, as in "1.2 MB"; none above, as in "240 MB".
    if value < 10. && unit != "KB" {
        format!("{value:.1} {unit}")
    } else {
        format!("{} {unit}", value.round() as u64)
    }
}

fn time_left(seconds: u32) -> String {
    if seconds < 60 {
        format!("{seconds} s left")
    } else if seconds < 3600 {
        format!("{} min left", seconds.div_ceil(60))
    } else {
        format!("{} h left", seconds.div_ceil(3600))
    }
}

pub fn status(download: &Download) -> String {
    let so_far = if download.total > 0. {
        format!(
            "{} of {}",
            size_number(download.received, download.total),
            size(download.total)
        )
    } else {
        size(download.received)
    };
    match download.state {
        _ if download.dangerous => "This file may be harmful".into(),
        DownloadState::InProgress if download.paused => format!("Paused · {so_far}"),
        DownloadState::InProgress => match download.seconds_left {
            Some(seconds) => format!("{so_far} · {}", time_left(seconds)),
            None => so_far,
        },
        DownloadState::Complete if !download.file_exists => format!("Deleted · {}", download.host),
        DownloadState::Complete => format!(
            "{} · {}",
            size(download.total.max(download.received)),
            download.host
        ),
        DownloadState::Cancelled => format!("Cancelled · {}", download.host),
        DownloadState::Interrupted => format!("Failed · {}", download.host),
    }
}

/// "63 of 240 MB": the part so far in the whole's unit, without repeating
/// it.
fn size_number(part: f64, whole: f64) -> String {
    let whole_text = size(whole);
    let unit = whole_text.rsplit(' ').next().unwrap_or("");
    let part_text = size(part);
    match part_text.rsplit_once(' ') {
        Some((number, part_unit)) if part_unit == unit => number.to_string(),
        _ => part_text,
    }
}

/// How far along, from 0 to 1, for the progress bar; `None` when there is
/// no bar to show.
pub fn progress(download: &Download) -> Option<f32> {
    (download.state == DownloadState::InProgress && !download.dangerous).then(|| {
        if download.total > 0. {
            (download.received / download.total).clamp(0., 1.) as f32
        } else {
            0.
        }
    })
}

/// An icon for the file's kind, by its extension.
pub fn icon(name: &str) -> &'static str {
    use crate::icons;
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "zip" | "gz" | "tgz" | "tar" | "7z" | "rar" | "xz" | "bz2" | "zst" => icons::ARCHIVE,
        "pdf" | "doc" | "docx" | "txt" | "md" | "rtf" | "odt" | "pages" | "csv" | "xls"
        | "xlsx" | "ppt" | "pptx" | "key" | "epub" => icons::DOCUMENT,
        "ics" | "ical" | "vcs" => icons::CALENDAR,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" | "avif" | "bmp" | "tiff" => {
            icons::IMAGE
        }
        "mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" => icons::VIDEO,
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" => icons::AUDIO,
        "exe" | "msi" | "msix" | "dmg" | "pkg" | "appx" | "deb" | "rpm" | "apk" => icons::APP,
        _ => icons::FILE,
    }
}

pub fn any_running(downloads: &[Download]) -> bool {
    downloads
        .iter()
        .any(|download| download.state == DownloadState::InProgress && !download.paused)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn download(state: DownloadState) -> Download {
        Download {
            id: 1,
            name: "cef_binary_156_macosarm64.tar.bz2".into(),
            host: "localhost".into(),
            state,
            paused: false,
            received: 63. * 1024. * 1024.,
            total: 240. * 1024. * 1024.,
            seconds_left: Some(40),
            dangerous: false,
            can_resume: false,
            file_exists: true,
            started: 0.,
            path: String::new(),
        }
    }

    #[test]
    fn a_file_gets_the_icon_for_its_kind() {
        use crate::icons;
        assert_eq!(icon("chromium-src.tar.gz"), icons::ARCHIVE);
        assert_eq!(icon("Kolam Patterns.PDF"), icons::DOCUMENT);
        assert_eq!(icon("flight-itinerary.ics"), icons::CALENDAR);
        assert_eq!(icon("photo.heic"), icons::IMAGE);
        assert_eq!(icon("jaal-setup.msi"), icons::APP);
        assert_eq!(icon("README"), icons::FILE);
    }

    #[test]
    fn sizes_read_as_in_chromes_download_bubble() {
        assert_eq!(size(512.), "512 B");
        assert_eq!(size(18. * 1024.), "18 KB");
        assert_eq!(size(1.2 * 1024. * 1024.), "1.2 MB");
        assert_eq!(size(240. * 1024. * 1024.), "240 MB");
        assert_eq!(size(3.5 * 1024. * 1024. * 1024.), "3.5 GB");
    }

    #[test]
    fn a_running_download_reads_as_the_design_has_it() {
        assert_eq!(
            status(&download(DownloadState::InProgress)),
            "63 of 240 MB · 40 s left"
        );
        assert_eq!(
            progress(&download(DownloadState::InProgress)),
            Some(63. / 240.)
        );
    }

    #[test]
    fn other_states_say_what_happened_and_where_from() {
        let paused = Download {
            paused: true,
            ..download(DownloadState::InProgress)
        };
        assert_eq!(status(&paused), "Paused · 63 of 240 MB");
        let done = Download {
            received: 18. * 1024.,
            total: 18. * 1024.,
            ..download(DownloadState::Complete)
        };
        assert_eq!(status(&done), "18 KB · localhost");
        assert_eq!(progress(&done), None);
        let gone = Download {
            file_exists: false,
            ..done.clone()
        };
        assert_eq!(status(&gone), "Deleted · localhost");
        assert_eq!(
            status(&download(DownloadState::Interrupted)),
            "Failed · localhost"
        );
        assert_eq!(
            status(&download(DownloadState::Cancelled)),
            "Cancelled · localhost"
        );
    }

    #[test]
    fn a_dangerous_download_says_so_and_has_no_bar() {
        let dangerous = Download {
            dangerous: true,
            ..download(DownloadState::InProgress)
        };
        assert_eq!(status(&dangerous), "This file may be harmful");
        assert_eq!(progress(&dangerous), None);
    }

    #[test]
    fn unknown_sizes_and_times_are_left_out() {
        let unknown = Download {
            total: 0.,
            seconds_left: None,
            ..download(DownloadState::InProgress)
        };
        assert_eq!(status(&unknown), "63 MB");
        assert_eq!(progress(&unknown), Some(0.));
        let slow = Download {
            seconds_left: Some(150),
            ..download(DownloadState::InProgress)
        };
        assert_eq!(status(&slow), "63 of 240 MB · 3 min left");
    }
}
