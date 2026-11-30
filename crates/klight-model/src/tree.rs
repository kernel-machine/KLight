//! The order the FX tree lists functions and folders in: by name, in natural
//! order ("Scene 2" before "Scene 10"), case ignored, ties by id so that the
//! order is total and stable. The console's "next function" follows it.

use std::cmp::Ordering;

use crate::function::FunctionCategory;
use crate::ids::{FolderId, FunctionId};
use crate::show::Show;

/// Compares names in natural order: runs of digits count as numbers, the rest
/// is compared by lowercase letters.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    fn digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
        let mut run = String::new();
        while let Some(c) = chars.next_if(char::is_ascii_digit) {
            run.push(c);
        }
        run.trim_start_matches('0').to_owned()
    }
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let (na, nb) = (digits(&mut a), digits(&mut b));
                // Longer without leading zeros is the bigger number.
                let order = na.len().cmp(&nb.len()).then_with(|| na.cmp(&nb));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                a.next();
                b.next();
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
            }
        }
    }
}

/// Functions of `category` directly in `folder` (`None`: the top level of the
/// type), in tree order.
pub fn functions_in(
    show: &Show,
    category: FunctionCategory,
    folder: Option<FolderId>,
) -> Vec<FunctionId> {
    let mut found: Vec<_> = show
        .functions
        .iter()
        .filter(|f| f.kind.category() == category && f.folder == folder)
        .collect();
    found.sort_by(|a, b| natural_cmp(&a.name, &b.name).then_with(|| a.id.cmp(&b.id)));
    found.into_iter().map(|f| f.id).collect()
}

/// Subfolders of `parent` (`None`: top-level folders of the type), in tree
/// order.
pub fn folders_in(
    show: &Show,
    category: FunctionCategory,
    parent: Option<FolderId>,
) -> Vec<FolderId> {
    let mut found: Vec<_> = show
        .function_folders
        .iter()
        .filter(|f| f.category == category && f.parent == parent)
        .collect();
    found.sort_by(|a, b| natural_cmp(&a.name, &b.name).then_with(|| a.id.cmp(&b.id)));
    found.into_iter().map(|f| f.id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::function::{Function, FunctionFolder, FunctionKind, Scene};

    fn scene(id: u32, name: &str, folder: Option<u32>) -> Function {
        Function {
            id: FunctionId(id),
            name: name.to_owned(),
            kind: FunctionKind::Scene(Scene::default()),
            folder: folder.map(FolderId),
        }
    }

    fn folder(id: u32, name: &str, parent: Option<u32>) -> FunctionFolder {
        FunctionFolder {
            id: FolderId(id),
            category: FunctionCategory::Scene,
            name: name.to_owned(),
            parent: parent.map(FolderId),
        }
    }

    #[test]
    fn numbers_compare_as_numbers() {
        assert_eq!(natural_cmp("Scene 2", "Scene 10"), Ordering::Less);
        assert_eq!(natural_cmp("Scene 10", "Scene 2"), Ordering::Greater);
        assert_eq!(natural_cmp("a9", "a10"), Ordering::Less);
        assert_eq!(natural_cmp("a1", "a1"), Ordering::Equal);
    }

    #[test]
    fn case_is_ignored() {
        assert_eq!(natural_cmp("blue", "Red"), Ordering::Less);
        assert_eq!(natural_cmp("Blue", "blue"), Ordering::Equal);
        assert_eq!(natural_cmp("red", "Blue"), Ordering::Greater);
    }

    #[test]
    fn a_prefix_comes_first_and_digits_before_letters_do_not_panic() {
        assert_eq!(natural_cmp("Scene", "Scene 1"), Ordering::Less);
        assert_eq!(natural_cmp("", "a"), Ordering::Less);
        assert_eq!(natural_cmp("007", "7"), Ordering::Equal);
        // A number longer than any integer still compares by value.
        assert_eq!(
            natural_cmp("x99999999999999999999999", "x100000000000000000000000"),
            Ordering::Less
        );
    }

    #[test]
    fn functions_are_listed_by_name_then_id_inside_their_folder() {
        let show = Show {
            function_folders: vec![folder(1, "Songs", None)],
            functions: vec![
                scene(1, "Scene 10", None),
                scene(2, "scene 2", None),
                scene(3, "Same", None),
                scene(4, "same", None),
                scene(5, "Other folder", Some(1)),
            ],
            ..Show::default()
        };
        assert_eq!(
            functions_in(&show, FunctionCategory::Scene, None),
            vec![FunctionId(3), FunctionId(4), FunctionId(2), FunctionId(1)]
        );
        assert_eq!(
            functions_in(&show, FunctionCategory::Scene, Some(FolderId(1))),
            vec![FunctionId(5)]
        );
        assert!(functions_in(&show, FunctionCategory::Chaser, None).is_empty());
    }

    #[test]
    fn equal_names_are_told_apart_by_id_whatever_the_stored_order() {
        let show = Show {
            function_folders: vec![folder(8, "Same", None), folder(2, "same", None)],
            functions: vec![scene(9, "x", None), scene(3, "X", None)],
            ..Show::default()
        };
        assert_eq!(
            functions_in(&show, FunctionCategory::Scene, None),
            vec![FunctionId(3), FunctionId(9)]
        );
        assert_eq!(
            folders_in(&show, FunctionCategory::Scene, None),
            vec![FolderId(2), FolderId(8)]
        );
    }

    #[test]
    fn folders_are_listed_by_name_inside_their_parent() {
        let show = Show {
            function_folders: vec![
                folder(1, "B", None),
                folder(2, "a", None),
                folder(3, "Inner", Some(1)),
            ],
            ..Show::default()
        };
        assert_eq!(
            folders_in(&show, FunctionCategory::Scene, None),
            vec![FolderId(2), FolderId(1)]
        );
        assert_eq!(
            folders_in(&show, FunctionCategory::Scene, Some(FolderId(1))),
            vec![FolderId(3)]
        );
        assert!(folders_in(&show, FunctionCategory::Chaser, None).is_empty());
    }
}
