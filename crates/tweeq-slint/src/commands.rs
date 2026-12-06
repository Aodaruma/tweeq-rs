use crate::fuzzy_option_indices;

const RECENT_LIMIT: usize = 10;

/// Matches command labels, or resolves the host's recent IDs when the query is empty.
#[must_use]
pub fn command_indices<'a>(
    query: &str,
    commands: impl IntoIterator<Item = (&'a str, &'a str)>,
    history: impl IntoIterator<Item = &'a str>,
) -> Vec<usize> {
    if !query.is_empty() {
        return fuzzy_option_indices(query, commands.into_iter().map(|(_, label)| label));
    }
    let ids: Vec<_> = commands.into_iter().map(|(id, _)| id).collect();
    let mut recent = Vec::new();
    for id in history {
        if !id.is_empty()
            && let Some(index) = ids.iter().position(|command| *command == id)
            && !recent.contains(&index)
        {
            recent.push(index);
            if recent.len() == RECENT_LIMIT {
                break;
            }
        }
    }
    recent
}

/// Returns the host's next most-recent-first history after an invocation.
#[must_use]
pub fn remember_command<'a>(
    id: &'a str,
    history: impl IntoIterator<Item = &'a str>,
) -> Vec<&'a str> {
    let mut recent = Vec::new();
    for id in std::iter::once(id).chain(history) {
        if !id.is_empty() && !recent.contains(&id) {
            recent.push(id);
            if recent.len() == RECENT_LIMIT {
                break;
            }
        }
    }
    recent
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_search_and_recent_order_do_not_depend_on_display_labels() {
        let commands = [
            ("split", "Split view"),
            ("solo", "Solo track"),
            ("snap", "Snap"),
        ];
        assert_eq!(command_indices("spv", commands, []), [0]);
        assert_eq!(
            command_indices("", commands, ["deleted", "snap", "split", "snap", "solo"]),
            [2, 0, 1]
        );
        assert!(command_indices("", commands, []).is_empty());
    }

    #[test]
    fn history_deduplicates_and_discards_the_oldest_command() {
        let history = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11"];
        assert_eq!(
            remember_command("9", history),
            ["9", "1", "2", "3", "4", "5", "6", "7", "8", "10"]
        );
    }
}
