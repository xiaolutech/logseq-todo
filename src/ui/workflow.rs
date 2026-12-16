use logseq_graph::domain::TaskMarker;
use logseq_graph::source::PreferredWorkflow;
use logseq_todo::{presentation::work_status, tasks::status_group};

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum Workflow {
    Todo,
    #[default]
    Now,
}

#[derive(Clone, Copy)]
pub(super) struct StatusOptions {
    pub workflow: Workflow,
    pub show_waiting: bool,
}

impl From<PreferredWorkflow> for Workflow {
    fn from(value: PreferredWorkflow) -> Self {
        match value {
            PreferredWorkflow::Todo => Self::Todo,
            PreferredWorkflow::Now => Self::Now,
        }
    }
}

impl From<Workflow> for PreferredWorkflow {
    fn from(value: Workflow) -> Self {
        match value {
            Workflow::Todo => Self::Todo,
            Workflow::Now => Self::Now,
        }
    }
}

impl Workflow {
    fn pair(self) -> [TaskMarker; 2] {
        match self {
            Self::Todo => [TaskMarker::Todo, TaskMarker::Doing],
            Self::Now => [TaskMarker::Later, TaskMarker::Now],
        }
    }

    pub(super) fn toggle(self, marker: TaskMarker) -> Option<TaskMarker> {
        if self.pair().contains(&marker) {
            work_status(marker)
        } else {
            None
        }
    }

    pub(super) fn choices(
        self,
        current: TaskMarker,
        waiting: bool,
        detail: bool,
    ) -> Vec<TaskMarker> {
        let [first, second] = self.pair();
        let current = status_group(current);
        [
            TaskMarker::Todo,
            TaskMarker::Doing,
            TaskMarker::Later,
            TaskMarker::Now,
            TaskMarker::Waiting,
            TaskMarker::InProgress,
            TaskMarker::Done,
            TaskMarker::Canceled,
        ]
        .into_iter()
        .filter(|&marker| match marker {
            TaskMarker::Canceled => detail,
            TaskMarker::Done => true,
            TaskMarker::Waiting if waiting => true,
            _ => marker == current || marker == first || marker == second,
        })
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TaskMarker::*;

    #[test]
    fn choices_keep_the_exact_current_status_outside_the_workflow() {
        assert_eq!(
            Workflow::Todo.choices(Now, false, false),
            [Todo, Doing, Now, Done]
        );
        assert_eq!(
            Workflow::Todo.choices(Wait, false, false),
            [Todo, Doing, Waiting, Done]
        );
        assert_eq!(
            Workflow::Now.choices(InProgress, true, true),
            [Later, Now, Waiting, InProgress, Done, Canceled]
        );
        assert_eq!(
            Workflow::Now.choices(Canceled, false, false),
            [Later, Now, Done]
        );
        assert_eq!(Workflow::Now.toggle(Todo), None);
        assert_eq!(Workflow::Now.toggle(Now), Some(Later));
        assert_eq!(Workflow::Todo.toggle(Doing), Some(Todo));
    }
}
