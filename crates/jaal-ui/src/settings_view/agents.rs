//! Settings › AI › Connected agents: who is paired with jaal and how to
//! pair another, under the row that opens them.
#[cfg(windows)]
use super::controls::Kind;
use super::*;

const CONNECT: [(&str, &str); 2] = [
    (
        "Claude Code",
        "claude mcp add --scope user jaal -- jaal mcp",
    ),
    ("Codex", "codex mcp add jaal -- jaal mcp"),
];

#[cfg(windows)]
#[derive(Clone)]
pub(crate) struct ConnectedAgent {
    pub id: String,
    pub name: String,
    pub access: &'static str,
}

impl SettingsView {
    /// The row's second line: the agents that can use jaal, and how far.
    pub(super) fn agents_summary(&self) -> String {
        #[cfg(windows)]
        match self.data.agents.as_slice() {
            [] => {}
            [one] => {
                return format!("{} can use jaal · {}", one.name, one.access.to_lowercase());
            }
            more => return format!("{} agents can use jaal", more.len()),
        }
        "Let Claude Code or Codex use jaal".into()
    }

    pub(super) fn agents_more(&self, cx: &mut Context<Self>) -> gpui::Div {
        let mut facts = self.paired_agents(cx);
        facts.extend(
            CONNECT.map(|(agent, command)| (agent.into(), self.code_line(command, None, false))),
        );
        facts.push((
            "To connect".into(),
            div()
                .child(
                    "Run its line in a new terminal, then approve the card jaal shows the first time.",
                )
                .into_any_element(),
        ));
        self.row_more(facts, Vec::new())
            .children(trace("ai-empty-AiAgents".into()))
    }

    #[cfg(windows)]
    fn paired_agents(&self, cx: &mut Context<Self>) -> Vec<(SharedString, AnyElement)> {
        self.data
            .agents
            .iter()
            .map(|agent| {
                let id = agent.id.clone();
                let revoke = self.row_button(
                    format!("revoke-agent-{}", agent.id),
                    "Revoke",
                    None,
                    Kind::Danger,
                    cx.listener(move |view, _, _, cx| {
                        let id = id.clone();
                        view.call(cx, move |shell, cx| shell.revoke_outside_agent(&id, cx));
                    }),
                );
                let access = div()
                    .flex()
                    .items_center()
                    .gap(px(space::S2))
                    .child(agent.access)
                    .child(revoke)
                    .into_any_element();
                (agent.name.clone().into(), access)
            })
            .collect()
    }

    #[cfg(not(windows))]
    fn paired_agents(&self, _: &mut Context<Self>) -> Vec<(SharedString, AnyElement)> {
        Vec::new()
    }
}
