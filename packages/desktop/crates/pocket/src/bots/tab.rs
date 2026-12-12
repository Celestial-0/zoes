//! Which page of a bot the main pane shows: its chat, or one of the pages its title pill and panel open.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    Chat,
    Automations,
    Connectors,
    Memory,
    Abilities,
    Settings,
}

impl Tab {
    /// The pages beside the chat, in the order their tabs show.
    pub(crate) const PAGES: [Tab; 5] = [Tab::Automations, Tab::Connectors, Tab::Memory, Tab::Abilities, Tab::Settings];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Tab::Chat => "Chat",
            Tab::Automations => "Automations",
            Tab::Connectors => "Connectors",
            Tab::Memory => "Memory",
            Tab::Abilities => "Abilities",
            Tab::Settings => "Settings",
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Tab::Chat => "comment",
            Tab::Automations => "bolt",
            Tab::Connectors => "link",
            Tab::Memory => "memory-stick",
            Tab::Abilities => "sparkle",
            Tab::Settings => "settings",
        }
    }

    /// The line under a page's title.
    pub(crate) fn line(self, bot: &str) -> String {
        match self {
            Tab::Chat => String::new(),
            Tab::Automations => format!("What wakes {bot} up: schedules, webhooks and other bots. One it makes waits for you to turn it on."),
            Tab::Connectors => format!("The tools and services {bot} can reach."),
            Tab::Memory => format!("Who {bot} is and what it has learned about how you work."),
            Tab::Abilities => format!("The skills {bot} has. A skill it writes waits for your approval."),
            Tab::Settings => format!("Who {bot} is, where it works, and what it may do without asking."),
        }
    }

    /// The pages drawn from SOUL.md and the bot's skills, which save the soul's edits on leaving.
    pub(crate) fn shows_soul(self) -> bool {
        matches!(self, Tab::Memory | Tab::Abilities | Tab::Settings)
    }
}

#[cfg(test)]
mod tests {
    use super::Tab;

    #[test]
    fn only_the_memory_abilities_and_settings_pages_hold_the_soul() {
        let soul: Vec<Tab> = Tab::PAGES.into_iter().filter(|t| t.shows_soul()).collect();
        assert_eq!(soul, [Tab::Memory, Tab::Abilities, Tab::Settings]);
        assert!(!Tab::Chat.shows_soul());
    }
}
