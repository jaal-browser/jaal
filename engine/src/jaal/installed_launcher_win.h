#ifndef JAAL_INSTALLED_LAUNCHER_WIN_H_
#define JAAL_INSTALLED_LAUNCHER_WIN_H_

#include "build/build_config.h"

#if BUILDFLAG(IS_WIN)

#include <optional>

#include "base/base_paths.h"
#include "base/command_line.h"
#include "base/files/file_path.h"
#include "base/files/file_util.h"
#include "base/logging.h"
#include "base/path_service.h"
#include "base/process/launch.h"
#include "chrome/common/chrome_switches.h"

namespace jaal {

// An older pin can point straight at chrome.exe. Hand off before Chromium
// contacts the singleton for its default data directory.
inline std::optional<int> RelaunchThroughInstalledLauncher(
    const base::CommandLine& command_line) {
  if (command_line.HasSwitch(switches::kUserDataDir) ||
      command_line.HasSwitch("headless")) {
    return std::nullopt;
  }

  base::FilePath exe;
  if (!base::PathService::Get(base::FILE_EXE, &exe)) {
    return std::nullopt;
  }
  const auto binaries = exe.DirName();
  const auto launcher = binaries.AppendASCII("jaal-launcher.exe");
  if (!base::PathExists(binaries.AppendASCII("sq.version")) ||
      !base::PathExists(binaries.DirName().AppendASCII("Update.exe")) ||
      !base::PathExists(launcher)) {
    return std::nullopt;
  }

  base::CommandLine launch(launcher);
  launch.AppendArguments(command_line, /*include_program=*/false);
  base::LaunchOptions options;
  options.grant_foreground_privilege =
      !command_line.HasSwitch("jaal-background");
  if (base::LaunchProcess(launch, options).IsValid()) {
    return 0;
  }
  LOG(ERROR) << "jaal: can't start the installed launcher " << launcher;
  constexpr int kExitLauncherFailed = 92;
  return kExitLauncherFailed;
}

}  // namespace jaal

#endif  // BUILDFLAG(IS_WIN)

#endif  // JAAL_INSTALLED_LAUNCHER_WIN_H_
