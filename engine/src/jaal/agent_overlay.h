#ifndef JAAL_AGENT_OVERLAY_H_
#define JAAL_AGENT_OVERLAY_H_

#include <memory>

#include "jaal/public/jaal_engine.h"

namespace content {
class WebContents;
}

namespace jaal {

class JaalAgentOverlay {
 public:
  JaalAgentOverlay();
  ~JaalAgentOverlay();

  void Style(const jaal_agent_overlay& style);
  void Target(jaal_rect rect, bool click, bool waiting);
  void Update(content::WebContents& contents, bool visible);

 private:
  class Painter;
  std::unique_ptr<Painter> painter_;
};

}  // namespace jaal

#endif  // JAAL_AGENT_OVERLAY_H_
