//! Settings › Passwords › Agent access and Agent activity: which logins
//! agents may use, who has access now, and what they did in 30 days.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Div, RenderImage, SharedString, WeakEntity, div, prelude::*, px,
};

use crate::shell::Shell;
use crate::theme::{Theme, TypeScale};
use crate::vault::{self, Access, Kind, Policy, Scope, Status};

const S1: f32 = 4.;
const S2: f32 = 8.;
const S3: f32 = 12.;
const S4: f32 = 16.;
const S6: f32 = 24.;
const ROW: f32 = 48.;
const CHIP: f32 = 24.;
const CONTROL: f32 = 32.;
const ICON: f32 = 16.;
const RADIUS_SMALL: f32 = 6.;
const RADIUS_MEDIUM: f32 = 8.;

#[derive(Clone)]
pub(crate) struct LoginRow {
    pub id: String,
    pub origin: String,
    pub username: String,
    /// What the user set. Use default follows the profile's rule.
    pub policy: Policy,
    pub icon: Option<Arc<RenderImage>>,
}

#[derive(Clone)]
pub(crate) struct GrantRow {
    /// Its place in the vault's grant list, for Revoke.
    pub index: usize,
    /// The name the agent gave itself, which nothing checks.
    pub agent: String,
    /// An outside pairing's grant, rather than a built-in thread's.
    pub outside: bool,
    pub origin: String,
    pub username: String,
    pub scope: Scope,
    pub last_used: i64,
    pub icon: Option<Arc<RenderImage>>,
}

#[derive(Clone)]
pub(crate) struct ActivityRow {
    pub entry: vault::Entry,
    pub icon: Option<Arc<RenderImage>>,
}

/// What both pages show, copied out of the shell for the Settings view.
#[derive(Clone, Default)]
pub(crate) struct VaultSettings {
    pub access: Access,
    pub logins: Vec<LoginRow>,
    pub grants: Vec<GrantRow>,
    /// Newest first.
    pub activity: Vec<ActivityRow>,
    pub locked: bool,
    pub now: i64,
    pub offset: i64,
}

impl VaultSettings {
    pub fn access_summary(&self) -> String {
        if !self.access.enabled {
            return "Off".into();
        }
        let by_default = self.access.logins == vault::grants::LoginRule::Allow;
        let allowed = self
            .logins
            .iter()
            .filter(|login| match login.policy {
                Policy::AlwaysAllow => true,
                Policy::Default => by_default,
                Policy::Ask | Policy::Never => false,
            })
            .count();
        match (self.logins.len(), self.grants.len()) {
            (0, _) => "No saved logins yet".into(),
            (logins, 0) => format!("{logins} logins · {allowed} always allowed"),
            (logins, grants) => format!("{logins} logins · {grants} with access now"),
        }
    }

    pub fn activity_summary(&self) -> String {
        match self.activity.len() {
            0 => "No agent sign-ins yet".into(),
            1 => "1 event in the last 30 days".into(),
            count => format!("{count} events in the last 30 days"),
        }
    }
}

type SetPolicy = Rc<dyn Fn(String, Policy, &mut App)>;
type Revoke = Rc<dyn Fn(usize, &mut App)>;

/// What a vault page can change, for the profile it shows.
pub(crate) struct Actions {
    pub policy: SetPolicy,
    pub revoke: Revoke,
    pub lock: Rc<dyn Fn(&mut App)>,
    pub back: Rc<dyn Fn(&mut App)>,
}

/// The Passwords subpages, which replace the section list while open.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum VaultPage {
    Access,
    Activity,
}

/// Work the vault pages hand to the shell.
type ShellAction = Box<dyn FnOnce(&mut Shell, &mut Context<Shell>)>;

impl Actions {
    /// Runs each change on the shell after the click, because the
    /// Settings view is mid-update when the click arrives.
    pub(crate) fn new(shell: WeakEntity<Shell>, back: Rc<dyn Fn(&mut App)>) -> Self {
        let later = move |cx: &mut App, action: ShellAction| {
            let shell = shell.clone();
            cx.defer(move |cx| {
                let _ = shell.update(cx, action);
            });
        };
        let (policy, revoke, lock) = (later.clone(), later.clone(), later);
        Self {
            policy: Rc::new(move |account, choice, cx| {
                policy(
                    cx,
                    Box::new(move |shell, cx| {
                        let profile = shell.own_vault_profile().to_owned();
                        shell.set_vault_policy(&profile, &account, choice, cx)
                    }),
                )
            }),
            revoke: Rc::new(move |index, cx| {
                revoke(
                    cx,
                    Box::new(move |shell, cx| {
                        let profile = shell.own_vault_profile().to_owned();
                        shell.revoke_vault_grant(&profile, index, cx)
                    }),
                )
            }),
            lock: Rc::new(move |cx| lock(cx, Box::new(|shell, cx| shell.lock_vault(cx)))),
            back,
        }
    }
}

/// The page column's width, in DIPs, that fits a login and its
/// Use default / Ask / Always allow / Never rule on one line.
pub(crate) const RULES_ON_ONE_LINE: f32 = 550.;

pub(crate) fn page(
    page: VaultPage,
    data: &VaultSettings,
    theme: &Theme,
    actions: &Actions,
    stack_rules: bool,
) -> Div {
    match page {
        VaultPage::Access => access_page(data, theme, actions, stack_rules),
        VaultPage::Activity => activity_page(data, theme, actions),
    }
}

fn icon(image: Option<&Arc<RenderImage>>, theme: &Theme) -> AnyElement {
    crate::favicons::render(image, crate::favicons::Ground::of(theme), ICON)
}

fn caption(theme: &Theme, text: impl Into<SharedString>) -> Div {
    div().caption().text_color(theme.ink_3).child(text.into())
}

fn header(
    theme: &Theme,
    title: &'static str,
    about: &'static str,
    back: Rc<dyn Fn(&mut App)>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(S1))
        .pb(px(S4))
        .child(
            div()
                .id("vault-back")
                .tab_index(0)
                .w_auto()
                .flex()
                .items_center()
                .h(px(CHIP))
                .caption()
                .text_color(theme.ink_3)
                .cursor_pointer()
                .hover(|style| style.text_color(theme.ink))
                .child("‹ Passwords")
                .on_click(move |_, _, cx| back(cx)),
        )
        .child(div().title().child(title))
        .child(caption(theme, about))
}

fn section(theme: &Theme, title: impl Into<SharedString>) -> Div {
    div()
        .pt(px(S6))
        .pb(px(S1))
        .caption()
        .strong()
        .text_color(theme.ink_3)
        .child(title.into())
}

fn row(id: SharedString, theme: &Theme) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .min_h(px(ROW))
        .px(px(S2))
        .flex()
        .items_center()
        .gap(px(S3))
        .rounded(px(RADIUS_MEDIUM))
        .hover(|style| style.bg(theme.fill_hover))
}

fn empty(theme: &Theme, title: &'static str, about: &'static str) -> Div {
    div()
        .py(px(S6))
        .px(px(S2))
        .flex()
        .flex_col()
        .gap(px(S1))
        .child(div().text_color(theme.ink_2).child(title))
        .child(caption(theme, about))
}

pub(crate) fn ago(when: i64, now: i64) -> String {
    let seconds = (now - when).max(0);
    match seconds {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86_400 => format!("{} h ago", seconds / 3600),
        _ => match seconds / 86_400 {
            1 => "yesterday".into(),
            days => format!("{days} days ago"),
        },
    }
}

/// Settings › Passwords › Agent access.
fn access_page(data: &VaultSettings, theme: &Theme, actions: &Actions, stack: bool) -> Div {
    let logins = data
        .logins
        .iter()
        .enumerate()
        .map(|(index, login)| login_row(index, login, theme, actions, stack));
    let grants = data
        .grants
        .iter()
        .map(|grant| grant_row(grant, data.now, theme, actions));
    div()
        .flex()
        .flex_col()
        .child(header(
            theme,
            "Agent access",
            "Agents sign in with these logins, and jaal fills the password. An agent never sees it.",
            actions.back.clone(),
        ))
        .child(section(theme, "Logins"))
        .when(data.logins.is_empty(), |page| {
            page.child(empty(
                theme,
                "No saved logins",
                "Logins you save in jaal show here, each with its own rule for agents.",
            ))
        })
        .children(logins)
        .child(section(theme, "Access now"))
        .when(data.grants.is_empty(), |page| {
            page.child(empty(
                theme,
                "No agent has access right now",
                "When you allow an agent for a thread or a site, it shows here until it ends.",
            ))
        })
        .children(grants)
        .child(lock_row(data.locked, theme, actions))
}

fn login_row(
    index: usize,
    login: &LoginRow,
    theme: &Theme,
    actions: &Actions,
    stack: bool,
) -> impl IntoElement {
    let chips = Policy::ALL.into_iter().map(|policy| {
        let on = policy == login.policy;
        let set = actions.policy.clone();
        let id = login.id.clone();
        div()
            .id(SharedString::from(format!("policy-{index}-{policy:?}")))
            .h(px(CHIP))
            .px(px(S2))
            .flex()
            .items_center()
            .rounded(px(RADIUS_SMALL))
            .caption()
            .cursor_pointer()
            .when(on, |chip| {
                chip.bg(theme.raised)
                    .text_color(theme.ink)
                    .strong()
                    .shadow(theme.raised_shadow.clone())
            })
            .when(!on, |chip| {
                chip.text_color(theme.ink_2)
                    .hover(|style| style.text_color(theme.ink))
            })
            .child(policy.label())
            .on_click(move |_, _, cx| set(id.clone(), policy, cx))
    });
    // A narrow page column puts the rule on its own line under the login.
    row(SharedString::from(format!("login-{index}")), theme)
        .when(stack, |row| row.flex_wrap())
        .py(px(S1))
        .child(icon(login.icon.as_ref(), theme))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .child(vault::site_label(&login.origin).to_owned()),
                )
                .child(caption(theme, login.username.clone()).truncate()),
        )
        .child(
            div()
                .flex_none()
                .ml_auto()
                .flex()
                .p(px(2.))
                .gap(px(2.))
                .rounded(px(RADIUS_MEDIUM))
                .bg(theme.fill)
                .children(chips),
        )
}

/// A grant's line and the caption under it. A pairing's site grant is keyed
/// to a name the agent reported, so it names the pairing that holds it, not
/// a verified agent.
fn grant_text(grant: &GrantRow, now: i64) -> (String, String) {
    let site = vault::site_label(&grant.origin);
    let (name, used) = (&grant.username, ago(grant.last_used, now));
    if grant.outside && grant.scope == Scope::Site {
        (
            format!("Always on {site} for this pairing (named {})", grant.agent),
            format!("{name} · used {used}"),
        )
    } else {
        let scope = grant.scope.label();
        (
            format!("{} · {site}", grant.agent),
            format!("{name} · {scope} · used {used}"),
        )
    }
}

fn grant_row(grant: &GrantRow, now: i64, theme: &Theme, actions: &Actions) -> impl IntoElement {
    let revoke = actions.revoke.clone();
    let index = grant.index;
    let (title, under) = grant_text(grant, now);
    row(SharedString::from(format!("grant-{index}")), theme)
        .child(icon(grant.icon.as_ref(), theme))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().child(title))
                .child(caption(theme, under).truncate()),
        )
        .child(
            div()
                .id(SharedString::from(format!("revoke-{index}")))
                .flex_none()
                .h(px(CONTROL))
                .px(px(S3))
                .flex()
                .items_center()
                .rounded(px(RADIUS_MEDIUM))
                .text_color(theme.ink_2)
                .cursor_pointer()
                .hover(|style| style.bg(theme.fill_hover).text_color(theme.ink))
                .child("Revoke")
                .on_click(move |_, _, cx| revoke(index, cx)),
        )
}

fn lock_row(locked: bool, theme: &Theme, actions: &Actions) -> impl IntoElement {
    let lock = actions.lock.clone();
    div()
        .pt(px(S6))
        .flex()
        .items_center()
        .gap(px(S3))
        .child(
            div()
                .id("vault-lock")
                .tab_index(0)
                .h(px(CONTROL))
                .px(px(S3))
                .flex()
                .items_center()
                .rounded(px(RADIUS_MEDIUM))
                .bg(theme.fill)
                .cursor_pointer()
                .hover(|style| style.bg(theme.fill_hover))
                .child(if locked { "Locked" } else { "Lock now" })
                .on_click(move |_, _, cx| lock(cx)),
        )
        .child(caption(
            theme,
            if locked {
                "Agents get \"locked\" until you confirm it's you."
            } else {
                "Ends thread access at once. Payment cards always ask."
            },
        ))
}

/// One activity entry as a sentence.
pub(crate) fn sentence(entry: &vault::Entry) -> String {
    let site = vault::site_label(&entry.site);
    let agent = &entry.agent;
    match entry.kind {
        Kind::Asked => format!("{agent} asked to sign in to {site}"),
        Kind::Approved => format!("You let {agent} sign in to {site}"),
        Kind::Denied => format!("You turned down {agent} on {site}"),
        Kind::Filled if entry.status == Some(Status::SignedIn) => {
            format!("{agent} signed in to {site}")
        }
        Kind::Filled => format!("jaal filled {site} for {agent}"),
        Kind::Refused => format!("{agent} couldn't sign in to {site}"),
        Kind::GrantEnded => format!("{agent}'s access to {site} ended"),
        Kind::Locked => "The vault locked".into(),
    }
}

fn status_words(status: Status) -> &'static str {
    match status {
        Status::SignedIn => "signed in",
        Status::Filled => "filled, not confirmed",
        Status::NeedsCode => "needed a code",
        Status::NeedsUser => "handed to you",
        Status::Denied => "not allowed",
        Status::NoAccount => "no saved login",
        Status::NoSigninForm => "no sign-in form",
        Status::WrongSite => "wrong site",
        Status::Locked => "vault locked",
    }
}

/// Settings › Passwords › Agent activity.
fn activity_page(data: &VaultSettings, theme: &Theme, actions: &Actions) -> Div {
    let mut page = div().flex().flex_col().child(header(
        theme,
        "Agent activity",
        "Every agent sign-in from the last 30 days. Agents can't read this list.",
        actions.back.clone(),
    ));
    if data.activity.is_empty() {
        return page.child(empty(
            theme,
            "No agent sign-ins yet",
            "When an agent asks to sign in for you, it shows here.",
        ));
    }
    let mut day = String::new();
    for (index, item) in data.activity.iter().enumerate() {
        let entry = &item.entry;
        let label = crate::library::day_label(entry.at, data.now, data.offset);
        if label != day {
            page = page.child(section(theme, label.clone()));
            day = label;
        }
        let mut detail: Vec<String> = Vec::new();
        if let Some(account) = &entry.account {
            detail.push(account.clone());
        }
        if let Some(scope) = entry.scope {
            detail.push(scope.label().into());
        }
        // "signed in" is already the sentence; every other status adds news.
        if let Some(status) = entry.status.filter(|status| *status != Status::SignedIn) {
            detail.push(status_words(status).into());
        }
        page = page.child(
            row(SharedString::from(format!("activity-{index}")), theme)
                .child(
                    div()
                        .w(px(64.))
                        .flex_none()
                        .caption()
                        .text_color(theme.ink_3)
                        .child(crate::library::clock_12(entry.at, data.offset)),
                )
                .child(icon(item.icon.as_ref(), theme))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().truncate().child(sentence(entry)))
                        .when(!detail.is_empty(), |text| {
                            text.child(caption(theme, detail.join(" · ")).truncate())
                        }),
                ),
        );
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: Kind, status: Option<Status>) -> vault::Entry {
        vault::Entry {
            at: 0,
            kind,
            agent: "Codex".into(),
            site: "https://www.github.com".into(),
            account: None,
            status,
            scope: None,
            thread: None,
        }
    }

    fn login(id: &str, policy: Policy) -> LoginRow {
        LoginRow {
            id: id.into(),
            origin: "https://github.com".into(),
            username: "ada".into(),
            policy,
            icon: None,
        }
    }

    #[test]
    fn activity_reads_as_plain_sentences() {
        assert_eq!(
            sentence(&entry(Kind::Filled, Some(Status::SignedIn))),
            "Codex signed in to github.com"
        );
        assert_eq!(
            sentence(&entry(Kind::Filled, Some(Status::NeedsCode))),
            "jaal filled github.com for Codex"
        );
        assert_eq!(
            sentence(&entry(Kind::Denied, None)),
            "You turned down Codex on github.com"
        );
        assert_eq!(sentence(&entry(Kind::Locked, None)), "The vault locked");
    }

    #[test]
    fn the_passwords_rows_summarize_access_and_activity() {
        let mut data = VaultSettings::default();
        assert_eq!(data.access_summary(), "No saved logins yet");
        assert_eq!(data.activity_summary(), "No agent sign-ins yet");
        data.logins = vec![
            login("a", Policy::AlwaysAllow),
            login("b", Policy::Ask),
            login("c", Policy::Never),
            login("d", Policy::Default),
        ];
        assert_eq!(data.access_summary(), "4 logins · 1 always allowed");
        data.access = Access::AGENT;
        assert_eq!(data.access_summary(), "4 logins · 2 always allowed");
        data.grants.push(GrantRow {
            index: 0,
            agent: "Claude".into(),
            outside: true,
            origin: "https://linear.app".into(),
            username: "ada".into(),
            scope: Scope::Site,
            last_used: 0,
            icon: None,
        });
        assert_eq!(data.access_summary(), "4 logins · 1 with access now");
        let text = |grant: &GrantRow| grant_text(grant, 30);
        assert_eq!(
            text(&data.grants[0]),
            (
                "Always on linear.app for this pairing (named Claude)".into(),
                "ada · used just now".into()
            )
        );
        data.grants[0].outside = false;
        assert_eq!(
            text(&data.grants[0]),
            (
                "Claude · linear.app".into(),
                "ada · Always for this site · used just now".into()
            )
        );
        data.activity.push(ActivityRow {
            entry: entry(Kind::Asked, None),
            icon: None,
        });
        assert_eq!(data.activity_summary(), "1 event in the last 30 days");
    }

    #[test]
    fn grant_ages_round_down_to_the_unit_shown() {
        assert_eq!(ago(100, 130), "just now");
        assert_eq!(ago(0, 25 * 60), "25 min ago");
        assert_eq!(ago(0, 3 * 3600 + 59), "3 h ago");
        assert_eq!(ago(0, 86_400 + 5), "yesterday");
        assert_eq!(ago(0, 12 * 86_400), "12 days ago");
    }
}
