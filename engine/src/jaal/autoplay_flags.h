#ifndef JAAL_AUTOPLAY_FLAGS_H_
#define JAAL_AUTOPLAY_FLAGS_H_

#include <stdint.h>

namespace jaal {

// An embedder bit in blink::mojom::AutoplayConfigurationClient's int32 flags.
// The Chromium autoplay flags at this pin occupy bits 0 through 2.
inline constexpr int32_t kAutoplayFlagRequirePageInteraction = 1 << 3;

}  // namespace jaal

#endif  // JAAL_AUTOPLAY_FLAGS_H_
