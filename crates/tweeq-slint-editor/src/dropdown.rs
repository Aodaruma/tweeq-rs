/// Returns option positions in fuzzy match order, without changing their IDs.
#[must_use]
pub fn fuzzy_option_indices(
    query: &str,
    labels: impl IntoIterator<Item = impl AsRef<str>>,
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let needle: Vec<_> = query.chars().collect();
    let mut matches: Vec<_> = labels
        .into_iter()
        .enumerate()
        .filter_map(|(index, label)| {
            if query.is_empty() {
                return Some(((0, 0), index));
            }
            let label = label.as_ref().to_lowercase();
            let rank = if label == query {
                (0, 0)
            } else if let Some(suffix) = label.strip_prefix(&query) {
                (1, suffix.len())
            } else if let Some(offset) = label.find(&query) {
                (2, offset)
            } else {
                fuzzy_rank(&needle, &label)?
            };
            Some((rank, index))
        })
        .collect();
    matches.sort_unstable();
    matches.into_iter().map(|(_, index)| index).collect()
}

fn fuzzy_rank(needle: &[char], label: &str) -> Option<(u8, usize)> {
    let text: Vec<_> = label.chars().collect();
    let mut cursor = 0;
    let mut distance = 0;
    for (offset, ch) in text.iter().enumerate() {
        if needle.get(cursor) == Some(ch) {
            distance += offset - cursor;
            cursor += 1;
        }
    }
    if cursor == needle.len() {
        return Some((3, distance));
    }
    if needle.len() < 4 {
        return None;
    }
    text.windows(needle.len())
        .position(|part| {
            let mut different = part
                .iter()
                .zip(needle)
                .enumerate()
                .filter_map(|(index, (a, b))| (a != b).then_some(index));
            different.next().is_some_and(|first| {
                let second = first + 1;
                different.next() == Some(second)
                    && part[first] == needle[second]
                    && part[second] == needle[first]
                    && different.next().is_none()
            })
        })
        .map(|offset| (4, offset))
}

#[cfg(test)]
mod tests {
    use super::fuzzy_option_indices;

    #[test]
    fn ranks_labels_and_keeps_model_indices() {
        let labels = [
            "Crab Apple",
            "Pineapple",
            "Apple",
            "Apricot",
            "Apple pie",
            "A papal event",
        ];
        assert_eq!(fuzzy_option_indices(" apple ", labels), [2, 4, 1, 0, 5]);
        assert_eq!(fuzzy_option_indices("aple", labels).first(), Some(&2));
        assert_eq!(fuzzy_option_indices("appel", labels), [2, 4, 1, 0]);
        assert!(fuzzy_option_indices("zzz", labels).is_empty());
        assert_eq!(fuzzy_option_indices("", ["é", "É"]), [0, 1]);
    }
}
