import type { browserToolHandler } from "./browser-tools";
import type { TurnToolBudget } from "./turn-tool-budget";

type Handler = ReturnType<typeof browserToolHandler>;

export function limitBrowserToolCalls(handler: Handler, budget: TurnToolBudget): Handler {
  return async (name, args) => {
    let ticket;
    try {
      ticket = budget.reserve(typeof name === "string" ? name : "", args, true);
      const result = await handler(name, args);
      ticket.result(result.content.flatMap((item) => item.type === "text" ? [item.text] : []).join("\n"));
      return result;
    } catch (error) {
      ticket?.failed();
      return {
        isError: true,
        content: [{ type: "text", text: error instanceof Error ? error.message : "Browser tool failed." }],
      };
    }
  };
}
