use super::dropdown::{Choice, Row};
use crate::composer::model_menu::listed_name;
use crate::models::{by_upstream, effort_label, model_options, model_or_default};
use crate::pick_menu::grouped;
use agents::ListedModel;

/// `provider`'s models as a Settings menu lists them, after the agent's own default, so a pick can be undone.
pub(crate) fn model_rows(provider: &str, offered: &[ListedModel], current: &str) -> Vec<Row> {
    let choice = |value: &str, label: &str| Choice { value: value.into(), label: label.into() };
    let default = (!offered.iter().any(|m| m.value.is_empty())).then(|| Row::Pick(choice("", i18n::t(&model_or_default("")))));
    let groups = by_upstream(provider, model_options(offered, current).collect(), |(_, _, upstream)| upstream);
    default
        .into_iter()
        .chain(grouped(groups.into_iter().map(|(who, models)| (who, models.into_iter().map(|(value, label, _)| choice(value, label)).collect()))))
        .collect()
}

pub(crate) fn effort_options(efforts: &[String], none: &str) -> Vec<(String, String)> {
    std::iter::once((String::new(), i18n::t(none).to_string())).chain(efforts.iter().map(|e| (e.clone(), i18n::t(&effort_label(e)).to_string()))).collect()
}

/// What a model menu's button says: the agent's own name for a model stays as the agent wrote it.
pub(crate) fn shown_model(model: &str, offered: &[ListedModel]) -> String {
    match listed_name(model, offered) {
        name if !offered.iter().any(|m| m.value == model) && model.is_empty() => i18n::t(&name).into(),
        name => name,
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, ListedModel, Row, effort_options, model_rows, shown_model};
    use crate::models::Models;

    fn listed(value: &str, name: &str) -> ListedModel {
        ListedModel { value: value.into(), name: name.into(), resolved: value.into(), ..ListedModel::default() }
    }

    fn served(upstream: &str, value: &str, name: &str) -> ListedModel {
        ListedModel { upstream: upstream.into(), ..listed(value, name) }
    }

    #[test]
    fn the_agents_that_run_other_makers_models_list_them_under_who_serves_each() {
        let models = [
            served("anthropic", "anthropic/claude-opus-4-5", "Claude Opus 4.5"),
            served("amazon-bedrock", "amazon-bedrock/claude-opus-4-5", "Claude Opus 4.5"),
            served("anthropic", "anthropic/claude-haiku-4-5", "Claude Haiku 4.5"),
        ];
        let shown = |provider: &str, current: &str| {
            let rows = model_rows(provider, &models, current);
            rows.into_iter()
                .map(|r| match r {
                    Row::Heading(who) => format!("# {who}"),
                    Row::Pick(Choice { label, .. }) => label,
                })
                .collect::<Vec<_>>()
        };
        for provider in ["opencode", "pi", "omp", "hermes"] {
            assert_eq!(shown(provider, "")[1..], ["# ANTHROPIC", "Claude Opus 4.5", "Claude Haiku 4.5", "# AMAZON BEDROCK", "Claude Opus 4.5"], "{provider}");
        }
        assert_eq!(shown("cursor", "")[1..], ["Claude Opus 4.5", "Claude Opus 4.5", "Claude Haiku 4.5"]);
        assert_eq!(shown("pi", "local")[1..3], ["# PI", "local"], "a stored model that names nobody sits under the agent");
    }

    #[test]
    fn a_settings_model_menu_offers_the_agent_default_first_and_only_once() {
        let first = |offered: &[ListedModel]| match model_rows("claude", offered, "opus").into_iter().next() {
            Some(Row::Pick(Choice { value, label })) => (value, label),
            _ => panic!("no pick first"),
        };
        assert_eq!(first(&[listed("opus", "Opus")]), (String::new(), "Agent default".to_string()));
        let models = Models::default();
        let rows = model_rows("hermes", models.offered("hermes", true), "");
        assert_eq!(rows, [Row::Pick(Choice { value: String::new(), label: "Agent default".into() })], "an agent with no list already offers it");
    }

    #[test]
    fn only_claude_code_offers_efforts() {
        assert_eq!(
            effort_options(&agents::providers::builtin_info("claude").efforts, "Agent default").iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>(),
            ["Agent default", "Low", "Medium", "High", "Extra high", "Max"]
        );
        assert_eq!(effort_options(&[], "Agent default").len(), 1);
    }

    #[test]
    fn a_model_the_agent_names_keeps_its_name_in_chinese_while_the_agent_default_is_translated() {
        let offered = [listed("auto", "Auto"), listed("default", "Default")];
        i18n::set(i18n::Locale::ChineseSimplified);
        let rows = model_rows("cursor", &offered, "auto");
        let shown = [shown_model("auto", &offered), shown_model("default", &offered), shown_model("", &offered)];
        i18n::set(i18n::Locale::English);
        let labels: Vec<&str> = rows.iter().filter_map(|r| if let Row::Pick(c) = r { Some(c.label.as_str()) } else { None }).collect();
        assert_eq!(labels, ["智能体默认", "Auto", "Default"]);
        assert_eq!(shown, ["Auto", "Default", "智能体默认"]);
    }
}
