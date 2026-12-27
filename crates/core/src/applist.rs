//! Pure alphabetical grouping and section offset math for Start's All apps list.
use crate::search::fold;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppsLayout {
    #[default]
    List,
    Grid,
}

/// Ordered jump-bar labels: digits/symbols/non-Latin first, then A–Z.
pub const LETTERS: [char; 27] = ['#', 'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z'];

/// Folded bucket letter for an app display name (`'#'` for digits, symbols, or non-Latin scripts).
pub fn letter_of(name: &str) -> char {
    let Some(first) = name.trim().chars().next() else { return '#' };
    let c = fold(first);
    if c.is_ascii_lowercase() {
        c.to_ascii_uppercase()
    } else {
        '#'
    }
}

/// Lowercased, accent-folded sort key so `"Ábc"` sorts cleanly next to `"abc"`.
pub fn sort_key(name: &str) -> String {
    name.trim().chars().map(fold).collect()
}

/// Group item indices by `LETTERS`, omitting empty groups and sorting each bucket alphabetically.
pub fn group_indices(names: &[&str]) -> Vec<(char, Vec<usize>)> {
    let mut buckets: Vec<(char, Vec<(String, usize)>)> = LETTERS.into_iter().map(|c| (c, Vec::new())).collect();
    for (idx, name) in names.iter().enumerate() {
        let ch = letter_of(name);
        if let Some((_, items)) = buckets.iter_mut().find(|(k, _)| *k == ch) {
            items.push((sort_key(name), idx));
        }
    }
    buckets
        .into_iter()
        .filter_map(|(ch, mut items)| {
            if items.is_empty() {
                return None;
            }
            items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            Some((ch, items.into_iter().map(|(_, i)| i).collect()))
        })
        .collect()
}

/// Exact Y offsets of each letter section relative to the start of the grouped list.
pub fn section_offsets(groups: &[(char, Vec<usize>)], header_h: f32, row_h: f32, cols: usize) -> Vec<(char, f32)> {
    let cols = cols.max(1);
    let mut y = 0.0f32;
    groups
        .iter()
        .map(|(ch, items)| {
            let at = y;
            let rows = items.len().div_ceil(cols) as f32;
            y += header_h + rows * row_h;
            (*ch, at)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letter_of_folds_accents_and_buckets_non_latin() {
        assert_eq!(letter_of("Antigravity"), 'A');
        assert_eq!(letter_of("  brave"), 'B');
        assert_eq!(letter_of("ÁNYK"), 'A');
        assert_eq!(letter_of("Łódź"), 'L');
        assert_eq!(letter_of("64Gram"), '#');
        assert_eq!(letter_of("中文"), '#');
        assert_eq!(letter_of(""), '#');
    }

    #[test]
    fn group_indices_orders_buckets_and_skips_empty() {
        let names = ["Zed", "7-Zip", "Ábc", "beta", "Alpha"];
        let g = group_indices(&names);
        assert_eq!(g.len(), 4);
        assert_eq!(g[0], ('#', vec![1]));
        assert_eq!(g[1], ('A', vec![2, 4]));
        assert_eq!(g[2], ('B', vec![3]));
        assert_eq!(g[3], ('Z', vec![0]));
    }

    #[test]
    fn section_offsets_match_two_column_layout() {
        let groups = vec![('#', vec![0]), ('A', vec![1, 2, 3]), ('C', vec![4, 5])];
        let offs = section_offsets(&groups, 26.0, 44.0, 2);
        assert_eq!(offs, vec![('#', 0.0), ('A', 70.0), ('C', 184.0)]);
    }
}
