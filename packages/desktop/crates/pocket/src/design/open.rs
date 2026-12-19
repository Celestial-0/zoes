/// A file name for a design's export: its title, kept to what any file system takes.
pub(super) fn export_name(title: &str) -> String {
    let stem: String =
        title.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '-' } else { c }).collect();
    let stem = stem.trim().trim_matches('.');
    format!("{}.html", if stem.is_empty() { "design" } else { stem })
}

#[cfg(test)]
mod tests {
    use super::export_name;

    #[test]
    fn an_export_is_named_after_the_title_with_what_a_file_system_refuses_replaced() {
        assert_eq!(export_name("Orbit · Portfolio/overview"), "Orbit · Portfolio-overview.html");
        assert_eq!(export_name("a:b*c"), "a-b-c.html");
    }

    #[test]
    fn an_export_without_a_usable_title_is_called_design() {
        assert_eq!(export_name(""), "design.html");
        assert_eq!(export_name(" .. "), "design.html");
    }
}
