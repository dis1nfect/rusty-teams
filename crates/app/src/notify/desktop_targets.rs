use std::collections::VecDeque;

use app_base::orgs::Org;
use gpui_kit::Entity;

use crate::app_state::AppState;

const CAPACITY: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct DesktopTarget {
    pub conversation_id: String,
    pub message_id: String,
    pub org: Option<Org>,
    pub watched_owner: Option<Entity<AppState>>,
    pub source: Option<Entity<AppState>>,
    pub is_channel: bool,
    pub proposal_id: Option<String>,
}

impl DesktopTarget {
    pub fn from_toast(toast: &super::stack::ToastModel) -> Self {
        Self {
            conversation_id: toast.conversation_id.clone(),
            message_id: toast.message_id.clone(),
            org: toast.org.clone(),
            source: toast.source.clone(),
            watched_owner: toast.watched_owner.clone(),
            is_channel: matches!(toast.kind, super::ChatKind::Channel { .. }),
            proposal_id: toast
                .agent
                .as_ref()
                .and_then(|agent| agent.proposal_id().map(str::to_owned)),
        }
    }

    pub fn owner(&self) -> Option<&Entity<AppState>> {
        self.source.as_ref().or(self.watched_owner.as_ref())
    }
}

#[derive(Default)]
pub struct DesktopTargets {
    entries: VecDeque<(u64, DesktopTarget)>,
}

impl DesktopTargets {
    pub fn remember(&mut self, id: u64, target: DesktopTarget) {
        if let Some(entry) = self.entries.iter_mut().find(|(known, _)| *known == id) {
            entry.1 = target;
            return;
        }
        if self.entries.len() == CAPACITY {
            self.entries.pop_front();
        }
        self.entries.push_back((id, target));
    }

    pub fn get(&self, id: u64) -> Option<&DesktopTarget> {
        self.entries
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, target)| target)
    }
}

#[cfg(test)]
mod tests {
    use super::{CAPACITY, DesktopTarget, DesktopTargets};

    fn target(conversation_id: &str) -> DesktopTarget {
        DesktopTarget {
            conversation_id: conversation_id.to_owned(),
            message_id: "m".to_owned(),
            org: None,
            watched_owner: None,
            source: None,
            is_channel: false,
            proposal_id: None,
        }
    }

    #[gpui_kit::test]
    fn a_watched_target_keeps_its_owner_after_the_stack_expires(cx: &mut gpui_kit::TestAppContext) {
        use crate::app_state::{AppState, Mode};
        use gpui_kit::AppContext as _;
        use std::sync::Arc;
        cx.update(gpui_kit::init);
        let owner = cx.update(|cx| {
            cx.new(|_| {
                AppState::new(
                    Arc::new(store::Store::open_in_memory().unwrap()),
                    Mode {
                        demo: true,
                        ..Default::default()
                    },
                )
            })
        });
        let mut stack = crate::notify::stack::ToastStack::default();
        let message = crate::org_watch::OrgMessage {
            org: app_base::orgs::Org {
                id: "abcd-01".into(),
                name: "Demo guest".into(),
                guest: true,
            },
            conversation_id: "shared".into(),
            message_id: "m".into(),
            chat_title: "Demo".into(),
            sender_name: "Demo".into(),
            preview: "Test".into(),
            direct: false,
        };
        let id = stack.push_org_message(&message, std::time::Instant::now());
        let toast = stack.get_mut(id).unwrap();
        toast.watched_owner = Some(owner.clone());
        toast.scope = "b/abcd-01/".into();
        assert!(toast.watched());
        assert!(
            stack
                .remove_conversation_where("shared", |toast| toast.scope == "a/abcd-01/")
                .is_empty()
        );
        let mut targets = DesktopTargets::default();
        targets.remember(id, DesktopTarget::from_toast(stack.get(id).unwrap()));
        stack.remove(id);
        targets.remember(id + 1, target("other"));
        let expired = targets.get(id).unwrap();
        assert_eq!(expired.owner(), Some(&owner));
        assert!(expired.source.is_none());
        assert_eq!(expired.org.as_ref(), Some(&message.org));
    }

    #[test]
    fn a_target_outlives_its_toast() {
        let mut targets = DesktopTargets::default();
        targets.remember(1, target("a"));
        targets.remember(2, target("b"));
        assert_eq!(targets.get(1), Some(&target("a")));
        assert_eq!(targets.get(3), None);
    }

    #[test]
    fn remembering_again_updates_without_growing() {
        let mut targets = DesktopTargets::default();
        targets.remember(1, target("a"));
        targets.remember(1, target("b"));
        assert_eq!(targets.get(1), Some(&target("b")));
        assert_eq!(targets.entries.len(), 1);
    }

    #[test]
    fn the_oldest_target_goes_first() {
        let mut targets = DesktopTargets::default();
        for id in 0..=CAPACITY as u64 {
            targets.remember(id, target("a"));
        }
        assert_eq!(targets.get(0), None);
        assert!(targets.get(1).is_some());
        assert!(targets.get(CAPACITY as u64).is_some());
    }
}
