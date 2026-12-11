#ifndef JAAL_BROWSER_SERVICE_PROTOCOL_H_
#define JAAL_BROWSER_SERVICE_PROTOCOL_H_

#include <array>
#include <optional>
#include <string_view>

#include "base/values.h"

namespace jaal::browser_service_protocol {

inline constexpr std::string_view kReadAX = "Accessibility.getFullAXTree";
inline constexpr std::string_view kEnableAX = "Accessibility.enable";
inline constexpr std::string_view kScrollToNode = "DOM.scrollIntoViewIfNeeded";
inline constexpr std::string_view kDescribeNode = "DOM.describeNode";
inline constexpr std::string_view kReadBox = "DOM.getBoxModel";
inline constexpr std::string_view kHitTest = "DOM.getNodeForLocation";
inline constexpr std::string_view kLayout = "Page.getLayoutMetrics";
inline constexpr std::string_view kScreenshot = "Page.captureScreenshot";
inline constexpr std::string_view kFocus = "DOM.focus";
inline constexpr std::string_view kMouse = "Input.dispatchMouseEvent";
inline constexpr std::string_view kKey = "Input.dispatchKeyEvent";
inline constexpr std::string_view kInsertText = "Input.insertText";
inline constexpr std::string_view kEnablePage = "Page.enable";
inline constexpr std::string_view kEnableNetwork = "Network.enable";
inline constexpr std::string_view kHandleDialog = "Page.handleJavaScriptDialog";
inline constexpr std::string_view kFocusEmulation =
    "Emulation.setFocusEmulationEnabled";
inline constexpr auto kMethods = std::to_array<std::string_view>(
    {kEnableAX, kReadAX, kScrollToNode, kReadBox, kHitTest, kLayout, kFocus,
     kMouse, kKey, kInsertText, kScreenshot, kDescribeNode, kEnablePage,
     kEnableNetwork, kHandleDialog, kFocusEmulation});

struct Key {
  std::string_view name;
  int windows_code;
  std::string_view text = {};
};

inline std::optional<Key> LookupKey(std::string_view name) {
  constexpr Key keys[] = {
      {"Enter", 13, "\r"}, {"Tab", 9},       {"Escape", 27},
      {" ", 32, " "},      {"Backspace", 8}, {"Delete", 46},
      {"ArrowLeft", 37},   {"ArrowUp", 38},  {"ArrowRight", 39},
      {"ArrowDown", 40},   {"Home", 36},     {"End", 35},
      {"PageUp", 33},      {"PageDown", 34}};
  for (const auto& key : keys) {
    if (key.name == name) {
      return key;
    }
  }
  if (name.size() == 1 && name[0] >= 'a' && name[0] <= 'z') {
    return Key{name, name[0] - 'a' + 'A', name};
  }
  if (name.size() == 1 && name[0] >= '0' && name[0] <= '9') {
    return Key{name, name[0], name};
  }
  return std::nullopt;
}

inline std::string_view Text(const base::DictValue& dict, std::string_view field) {
  const std::string* value = dict.FindStringByDottedPath(field);
  return value ? std::string_view(*value) : std::string_view();
}

}  // namespace jaal::browser_service_protocol
#endif  // JAAL_BROWSER_SERVICE_PROTOCOL_H_
