use super::*;

impl Shell {
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn tabs(&self) -> &[TabRow] {
        &self.tabs
    }

    pub(crate) fn active_row(&self) -> Option<&TabRow> {
        self.tabs.iter().find(|row| Some(row.tab) == self.active)
    }
}
