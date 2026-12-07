use std::sync::LazyLock;

/// Built-in composer shortcuts. Custom site searches live in Chromium.
pub(crate) struct BuiltinBang {
    pub aliases: &'static str,
    pub name: &'static str,
    pub home: &'static str,
    pub template: &'static str,
}

static BUILTINS: LazyLock<Vec<BuiltinBang>> = LazyLock::new(|| {
    include_str!("composer/bangs.tsv")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            let [aliases, name, home, template] = fields[..] else {
                panic!("invalid bang entry: {line}");
            };
            let bang = BuiltinBang {
                aliases,
                name,
                home,
                template,
            };
            assert!(
                bang.template.contains("{searchTerms}"),
                "missing search terms for {name}"
            );
            bang
        })
        .collect()
});

pub(crate) fn builtin_bangs() -> impl Iterator<Item = &'static BuiltinBang> {
    BUILTINS.iter()
}
