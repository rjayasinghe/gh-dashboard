use std::collections::{HashMap, HashSet};

use crate::config::NotificationSettings;
use crate::model::{DashboardItem, ItemComment};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DashboardChange {
    NewItem(DashboardItem),
    Updated {
        old: DashboardItem,
        new: DashboardItem,
    },
    NewComment {
        item: DashboardItem,
        comment: ItemComment,
    },
    StateChanged {
        old: DashboardItem,
        new: DashboardItem,
    },
}

impl DashboardChange {
    pub fn item(&self) -> &DashboardItem {
        match self {
            DashboardChange::NewItem(i) => i,
            DashboardChange::Updated { new, .. } => new,
            DashboardChange::NewComment { item, .. } => item,
            DashboardChange::StateChanged { new, .. } => new,
        }
    }
}

/// Pure diff of two item sets, filtered by the notification settings. Items that disappear from
/// `new` are intentionally ignored.
pub fn detect(
    old: &[DashboardItem],
    new: &[DashboardItem],
    settings: &NotificationSettings,
) -> Vec<DashboardChange> {
    if !settings.enabled {
        return vec![];
    }
    let old_by_id: HashMap<&str, &DashboardItem> = old.iter().map(|i| (i.id.as_str(), i)).collect();

    let mut changes = Vec::new();
    for item in new {
        let Some(prior) = old_by_id.get(item.id.as_str()) else {
            if settings.new_items {
                changes.push(DashboardChange::NewItem(item.clone()));
            }
            continue;
        };

        let state_changed = prior.state != item.state || prior.is_draft != item.is_draft;
        if state_changed {
            if settings.state_changes {
                changes.push(DashboardChange::StateChanged {
                    old: (*prior).clone(),
                    new: item.clone(),
                });
            }
        } else if item.updated_at > prior.updated_at && settings.updates {
            changes.push(DashboardChange::Updated {
                old: (*prior).clone(),
                new: item.clone(),
            });
        }

        if settings.comments {
            let known: HashSet<&str> = prior.comments.iter().map(|c| c.id.as_str()).collect();
            for comment in &item.comments {
                if !known.contains(comment.id.as_str()) {
                    changes.push(DashboardChange::NewComment {
                        item: item.clone(),
                        comment: comment.clone(),
                    });
                }
            }
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{IssueState, Section, testing::item};
    use chrono::{Duration, Utc};

    fn all_on() -> NotificationSettings {
        NotificationSettings::default()
    }

    fn comment(id: &str) -> ItemComment {
        ItemComment {
            id: id.into(),
            author: "x".into(),
            body: "hi".into(),
            created_at: Utc::now(),
        }
    }

    #[test]
    fn disabled_master_switch_yields_nothing() {
        let s = NotificationSettings {
            enabled: false,
            ..all_on()
        };
        assert!(detect(&[], &[item("a", Section::MyPrs)], &s).is_empty());
    }

    #[test]
    fn new_item_detected_and_can_be_silenced() {
        let new = [item("a", Section::MyPrs)];
        assert!(matches!(
            detect(&[], &new, &all_on()).as_slice(),
            [DashboardChange::NewItem(_)]
        ));
        let s = NotificationSettings {
            new_items: false,
            ..all_on()
        };
        assert!(detect(&[], &new, &s).is_empty());
    }

    #[test]
    fn unchanged_items_produce_nothing() {
        let a = item("a", Section::MyPrs);
        assert!(
            detect(
                std::slice::from_ref(&a),
                std::slice::from_ref(&a),
                &all_on()
            )
            .is_empty()
        );
    }

    #[test]
    fn removed_items_are_ignored() {
        let a = item("a", Section::MyPrs);
        assert!(detect(&[a], &[], &all_on()).is_empty());
    }

    #[test]
    fn updated_at_bump_is_an_update() {
        let old = item("a", Section::MyPrs);
        let mut new = old.clone();
        new.updated_at += Duration::minutes(5);
        assert!(matches!(
            detect(&[old], &[new], &all_on()).as_slice(),
            [DashboardChange::Updated { .. }]
        ));
    }

    #[test]
    fn state_change_supersedes_update() {
        let old = item("a", Section::MyPrs);
        let mut new = old.clone();
        new.updated_at += Duration::minutes(5);
        new.state = IssueState::Merged;
        assert!(matches!(
            detect(&[old], &[new], &all_on()).as_slice(),
            [DashboardChange::StateChanged { .. }]
        ));
    }

    #[test]
    fn draft_toggle_is_a_state_change() {
        let mut old = item("a", Section::MyPrs);
        old.is_draft = true;
        let mut new = old.clone();
        new.is_draft = false;
        assert!(matches!(
            detect(&[old], &[new], &all_on()).as_slice(),
            [DashboardChange::StateChanged { .. }]
        ));
    }

    #[test]
    fn each_new_comment_is_reported_independently_of_update() {
        let mut old = item("a", Section::MyPrs);
        old.comments = vec![comment("c1")];
        let mut new = old.clone();
        new.comments = vec![comment("c3"), comment("c2"), comment("c1")];
        let changes = detect(&[old], &[new], &all_on());
        assert_eq!(changes.len(), 2);
        assert!(
            changes
                .iter()
                .all(|c| matches!(c, DashboardChange::NewComment { .. }))
        );
    }

    #[test]
    fn comment_flag_off_silences_comments_only() {
        let old = item("a", Section::MyPrs);
        let mut new = old.clone();
        new.updated_at += Duration::minutes(1);
        new.comments = vec![comment("c1")];
        let s = NotificationSettings {
            comments: false,
            ..all_on()
        };
        assert!(matches!(
            detect(&[old], &[new], &s).as_slice(),
            [DashboardChange::Updated { .. }]
        ));
    }
}
