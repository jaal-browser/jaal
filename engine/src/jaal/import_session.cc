#include "jaal/import_sources.h"

#include <algorithm>
#include <cstdint>
#include <string_view>
#include <utility>

#include "base/files/file_util.h"
#include "base/json/json_reader.h"

namespace jaal::import {

namespace {

constexpr size_t kMaxSessionBytes = 64 * 1024 * 1024;
constexpr std::string_view kMozLz4Header("mozLz40\0", 8);

// Gecko writes an LZ4 block preceded by its magic and a little-endian
// uncompressed size. Chromium does not ship an LZ4 decoder.
std::optional<std::string> DecodeSession(std::string_view input) {
  if (!input.starts_with(kMozLz4Header) || input.size() < 12) {
    return std::nullopt;
  }
  input.remove_prefix(kMozLz4Header.size());
  size_t size = 0;
  for (size_t i = 0; i < 4; ++i) {
    size |= static_cast<size_t>(static_cast<uint8_t>(input[i])) << (8 * i);
  }
  input.remove_prefix(4);
  if (size > kMaxSessionBytes) {
    return std::nullopt;
  }
  std::string output;
  output.reserve(size);
  auto byte = [&]() {
    uint8_t value = static_cast<uint8_t>(input.front());
    input.remove_prefix(1);
    return value;
  };
  auto length = [&](size_t initial) -> std::optional<size_t> {
    if (initial < 15) {
      return initial;
    }
    size_t count = initial;
    while (!input.empty()) {
      const uint8_t extra = byte();
      count += extra;
      if (extra != 255) {
        return count;
      }
    }
    return std::nullopt;
  };
  while (!input.empty()) {
    const uint8_t token = byte();
    const auto literals = length(token >> 4);
    if (!literals || *literals > input.size() ||
        *literals > size - output.size()) {
      return std::nullopt;
    }
    output.append(input.substr(0, *literals));
    input.remove_prefix(*literals);
    if (input.empty()) {
      break;
    }
    if (input.size() < 2) {
      return std::nullopt;
    }
    const size_t low = byte();
    const size_t offset = low | (static_cast<size_t>(byte()) << 8);
    const auto match = length(token & 15);
    if (!offset || offset > output.size() || !match ||
        *match + 4 > size - output.size()) {
      return std::nullopt;
    }
    for (size_t i = 0; i < *match + 4; ++i) {
      output.push_back(output[output.size() - offset]);
    }
  }
  return output.size() == size ? std::make_optional(std::move(output))
                               : std::nullopt;
}

std::string Text(const base::DictValue& dict, const char* key) {
  const std::string* value = dict.FindString(key);
  return value ? *value : std::string();
}

std::optional<base::DictValue> ZenTab(const base::DictValue& tab) {
  if (tab.FindBool("zenIsEmpty").value_or(false) ||
      tab.FindBool("zenIsGlance").value_or(false) ||
      tab.FindBool("isPrivate").value_or(false)) {
    return std::nullopt;
  }
  const base::ListValue* entries = tab.FindList("entries");
  if (!entries || entries->empty()) {
    return std::nullopt;
  }
  // Gecko uses a one-based index. Without it, the last entry is current.
  const int index =
      tab.FindInt("index").value_or(static_cast<int>(entries->size()));
  if (index < 1 || static_cast<size_t>(index) > entries->size()) {
    return std::nullopt;
  }
  const base::DictValue* entry = (*entries)[index - 1].GetIfDict();
  if (!entry) {
    return std::nullopt;
  }
  const GURL url(Text(*entry, "url"));
  if (!url.is_valid() || !url.SchemeIsHTTPOrHTTPS()) {
    return std::nullopt;
  }
  const std::string* label = tab.FindString("zenStaticLabel");
  return base::DictValue()
      .Set("title", label && !label->empty() ? *label : Text(*entry, "title"))
      .Set("url", url.spec());
}

base::DictValue ParseZenSidebar(const base::ListValue& spaces,
                                const base::ListValue& tabs) {
  base::ListValue favorites;
  base::ListValue out;
  for (const base::Value& value : spaces) {
    const base::DictValue* space = value.GetIfDict();
    if (!space || Text(*space, "uuid").empty()) {
      continue;
    }
    out.Append(base::DictValue()
                   .Set("id", Text(*space, "uuid"))
                   .Set("title", Text(*space, "name"))
                   .Set("emoji", Text(*space, "icon"))
                   .Set("profile", "Default")
                   .Set("colors", base::ListValue())
                   .Set("items", base::ListValue())
                   .Set("today", base::ListValue()));
  }
  for (const base::Value& value : tabs) {
    const base::DictValue* tab = value.GetIfDict();
    if (!tab) {
      continue;
    }
    auto saved = ZenTab(*tab);
    if (!saved) {
      continue;
    }
    if (tab->FindBool("zenEssential").value_or(false)) {
      favorites.Append(std::move(*saved).Set("profile", "Default"));
      continue;
    }
    const std::string id = Text(*tab, "zenWorkspace");
    auto space = std::ranges::find_if(out, [&](const base::Value& entry) {
      return *entry.GetDict().FindString("id") == id;
    });
    if (space == out.end()) {
      // Unassigned tabs belong to the first space.
      space = out.begin();
    }
    if (space == out.end()) {
      continue;
    }
    const bool pinned = tab->FindBool("pinned").value_or(false);
    if (pinned) {
      saved->Set("kind", "tab");
      saved->Set("renamed", tab->FindString("zenStaticLabel") != nullptr);
    }
    space->GetDict()
        .FindList(pinned ? "items" : "today")
        ->Append(std::move(*saved));
  }
  return base::DictValue()
      .Set("favorites", std::move(favorites))
      .Set("spaces", std::move(out));
}

}  // namespace

base::FilePath ZenSessionFile(const base::FilePath& profile_dir) {
  return profile_dir.AppendASCII("zen-sessions.jsonlz4");
}

base::expected<base::DictValue, std::string> ReadZenSidebar(
    const base::FilePath& file) {
  std::string compressed;
  if (!base::ReadFileToStringWithMaxSize(file, &compressed, kMaxSessionBytes)) {
    return base::unexpected(base::PathExists(file) ? kUnreadable : kMissing);
  }
  auto json = DecodeSession(compressed);
  auto session = json ? base::JSONReader::ReadDict(*json, base::JSON_PARSE_RFC)
                      : std::nullopt;
  const base::ListValue* spaces =
      session ? session->FindList("spaces") : nullptr;
  const base::ListValue* tabs = session ? session->FindList("tabs") : nullptr;
  if (!spaces || !tabs) {
    return base::unexpected(kUnreadable);
  }
  return ParseZenSidebar(*spaces, *tabs);
}

}  // namespace jaal::import
