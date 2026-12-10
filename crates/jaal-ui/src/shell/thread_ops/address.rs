use crate::shell::Shell;

impl Shell {
    /// A tab's row reads as current only while its page is in front, not
    /// under the Library or a thread.
    pub(in crate::shell) fn page_in_front(&self) -> bool {
        self.library_view.is_none() && self.selected_thread.is_none()
    }

    /// The address field's host and path. A thread's page reads as jaal's
    /// own address, as the Library's does.
    pub(in crate::shell) fn shown_address(&self) -> (String, String) {
        match &self.selected_thread {
            Some(thread) => ("jaal".into(), format!("/thread/{}", slug(&thread.title))),
            None => self
                .active_row()
                .map(|row| crate::shell::split_url(&row.url))
                .unwrap_or_default(),
        }
    }
}

/// "Book a study room!" as "book-a-study-room", for the address field.
fn slug(title: &str) -> String {
    let words: Vec<String> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut slug = String::new();
    for word in words {
        if slug.len() + 1 + word.len() > 48 {
            break;
        }
        if !slug.is_empty() {
            slug.push('-');
        }
        slug.push_str(&word);
    }
    slug
}

#[cfg(test)]
mod tests {
    use super::slug;

    #[test]
    fn a_thread_reads_as_a_jaal_address() {
        assert_eq!(slug("Book a study room!"), "book-a-study-room");
        assert_eq!(
            slug("Compare Vercel and Cloudflare pricing for a small app, please"),
            "compare-vercel-and-cloudflare-pricing-for-a"
        );
    }
}
