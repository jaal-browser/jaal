mod answers;
mod bangs;
mod intent;
mod learning;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the composer stopped taking `@` tabs; the thread page's prompt box takes this over"
    )
)]
mod mention;
mod threads;

pub(crate) use bangs::builtin_icon;
pub(crate) use intent::{
    BangChip, Catalog, Entry, Query, Source, close_tabs, learning_action, matches_domain, rank,
    suffix,
};
pub(crate) use learning::Learning;
pub(crate) use mention::MAX_TABS;
#[expect(
    unused_imports,
    reason = "the thread page's prompt box takes `@` over from the composer"
)]
pub(crate) use mention::{mention_query, mention_rows, without_mention};
pub(crate) use threads::add_threads;
