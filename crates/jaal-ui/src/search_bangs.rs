pub(crate) struct BuiltinBang {
    pub aliases: &'static str,
    pub name: &'static str,
    pub home: &'static str,
    pub template: &'static str,
}

pub(crate) fn builtin_bangs() -> impl Iterator<Item = BuiltinBang> {
    include_str!("composer/bangs.tsv")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let mut fields = line.split('\t');
            BuiltinBang {
                aliases: fields.next().expect("bang aliases"),
                name: fields.next().expect("bang name"),
                home: fields.next().expect("bang home"),
                template: fields.next().expect("bang template"),
            }
        })
}
