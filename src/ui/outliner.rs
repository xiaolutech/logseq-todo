//! The Zoom outline's in-place editor: one block at a time, written through the command queue.
//!
//! A block is addressed by its owner task and its index in that task's outline, plus the text it
//! was read with, so a write queued behind another one still lands on the block it was typed into
//! or is refused as stale.

use gpui::{
    App, Context, Entity, Focusable, KeyBinding, KeyDownEvent, Subscription, Window, actions,
    prelude::*,
};
use gpui_component::input::{InputEvent, RopeExt, TextareaState};
use logseq_todo::tasks::{BlockAt, BlockEdit, Change, OutlineEntry, Task, TaskId};

use super::TodoApp;
use super::command::Command;
use super::components::task::{BlockTarget, OUTLINE_BLOCK_CONTEXT, OutlineDraft};

actions!(
    outline_block,
    [NewBlock, IndentBlock, OutdentBlock, DeleteBlock]
);

/// The outliner keys win over the text input's own while a block's editor has the keyboard.
pub(super) fn init(cx: &mut App) {
    let context = format!("{OUTLINE_BLOCK_CONTEXT} > Input");
    let context = Some(context.as_str());
    cx.bind_keys([
        KeyBinding::new("enter", NewBlock, context),
        KeyBinding::new("tab", IndentBlock, context),
        KeyBinding::new("shift-tab", OutdentBlock, context),
        KeyBinding::new("backspace", DeleteBlock, context),
    ]);
}

#[derive(Clone, Copy)]
pub(super) enum BlockKey {
    Enter,
    Indent,
    Outdent,
    Backspace,
    Escape,
}

pub(super) struct BlockDraft {
    pub(super) owner: TaskId,
    pub(super) target: BlockTarget,
    pub(super) input: Entity<TextareaState>,
    /// The text the target holds as far as this draft knows: the block itself for an entry, the
    /// block it follows for a new one.
    anchor: String,
    pub(super) level: u32,
    /// The task this block is, edited by its title instead of its raw text.
    task: Option<TaskId>,
    /// The block was written by this draft and has not been listed back yet, so it has no
    /// children and the listed outline may not hold it.
    fresh: bool,
    /// The last write this draft queued, kept until it lands so a refused one reopens the draft.
    queued: Option<Pending>,
    _subscriptions: Vec<Subscription>,
}

/// A text write queued from a draft, with where the draft stood before it.
struct Pending {
    id: TaskId,
    write: Queued,
    target: BlockTarget,
    anchor: String,
    fresh: bool,
}

/// The part of a [`Change`] that carries a block's typed text.
#[derive(PartialEq)]
pub(super) enum Queued {
    Block(BlockEdit),
    Title(String),
}

impl Queued {
    pub(super) fn of(change: &Change) -> Option<Self> {
        match change {
            Change::Block(edit) => Some(Self::Block(edit.clone())),
            Change::Title(title) => Some(Self::Title(title.clone())),
            _ => None,
        }
    }
}

impl BlockDraft {
    pub(super) fn view(&self) -> OutlineDraft {
        OutlineDraft {
            owner: self.owner.clone(),
            target: self.target.clone(),
            level: self.level,
            input: self.input.clone(),
        }
    }
}

/// Where the block a draft holds sits after its writes, and what it holds.
struct Committed {
    index: usize,
    text: String,
    level: u32,
    fresh: bool,
}

impl TodoApp {
    fn outline_entry(&self, owner: &TaskId, index: usize) -> Option<&OutlineEntry> {
        self.tasks[self.task_index(owner)?].outline().get(index)
    }

    fn has_children(&self, owner: &TaskId, index: usize) -> bool {
        let Some(task) = self.task_index(owner).map(|task| &self.tasks[task]) else {
            return false;
        };
        task.outline()
            .get(index)
            .is_some_and(|entry| entry.has_children())
    }

    /// Open the editor on one block of the Zoom outline, committing the one already open.
    pub(super) fn edit_block(
        &mut self,
        owner: TaskId,
        target: BlockTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_block(cx);
        let (anchor, text, level, task) = match target {
            BlockTarget::Entry(index) => {
                let Some(entry) = self.outline_entry(&owner, index) else {
                    return;
                };
                let task = entry.task().cloned();
                let text = match task.as_ref().and_then(|task| self.task_index(task)) {
                    Some(task) => self.tasks[task].editable_text(),
                    None => entry.source().to_owned(),
                };
                (
                    entry.source().to_owned(),
                    text,
                    entry.bullet().level(),
                    task,
                )
            }
            BlockTarget::After(index) => {
                let Some(entry) = self.outline_entry(&owner, index) else {
                    return;
                };
                (
                    entry.source().to_owned(),
                    String::new(),
                    entry.bullet().level(),
                    None,
                )
            }
            BlockTarget::Append => (String::new(), String::new(), 1, None),
        };
        self.open_block(owner, target, anchor, level, task, false, &text, window, cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn open_block(
        &mut self,
        owner: TaskId,
        target: BlockTarget,
        anchor: String,
        level: u32,
        task: Option<TaskId>,
        fresh: bool,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor.is_none() {
            return;
        }
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 20)
                .soft_wrap(true)
                .default_value(text.to_owned())
        });
        let subscriptions = vec![
            cx.observe(&input, |_, _, cx| cx.notify()),
            cx.subscribe_in(&input, window, |app, input, event, _, cx| {
                if matches!(event, InputEvent::Blur)
                    && app
                        .editor
                        .as_ref()
                        .and_then(|editor| editor.block.as_ref())
                        .is_some_and(|draft| draft.input == *input)
                {
                    app.close_block(cx);
                    cx.notify();
                }
            }),
        ];
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            let end = input.text().offset_to_position(text.len());
            input.set_cursor_position(end, window, cx);
        });
        if let Some(editor) = &mut self.editor {
            editor.block = Some(BlockDraft {
                owner,
                target,
                input,
                anchor,
                level,
                task,
                fresh,
                queued: None,
                _subscriptions: subscriptions,
            });
        }
        cx.notify();
    }

    /// Commit the open block and close its editor.
    pub(super) fn close_block(&mut self, cx: &mut Context<Self>) {
        self.commit_block(cx);
        self.park_block();
    }

    /// Close the editor, keeping its draft aside until the write it queued lands.
    fn park_block(&mut self) {
        if let Some(editor) = &mut self.editor
            && let Some(draft) = editor.block.take()
            && draft.queued.is_some()
        {
            editor.parked.push(draft);
        }
    }

    /// A queued write finished: a refused one reopens its draft with the typed text, as it stood
    /// before the write.
    pub(super) fn settle_block(
        &mut self,
        id: &TaskId,
        write: &Queued,
        refused: bool,
        cx: &mut Context<Self>,
    ) {
        let matches = |draft: &BlockDraft| {
            draft
                .queued
                .as_ref()
                .is_some_and(|pending| &pending.id == id && &pending.write == write)
        };
        let Some(editor) = &mut self.editor else {
            return;
        };
        let draft = if editor.block.as_ref().is_some_and(matches) {
            if refused {
                editor.block.take()
            } else {
                if let Some(open) = &mut editor.block {
                    open.queued = None;
                }
                None
            }
        } else {
            let parked = editor.parked.iter().position(matches);
            parked
                .map(|index| editor.parked.remove(index))
                .filter(|_| refused)
        };
        let Some(mut draft) = draft else {
            return;
        };
        if let Some(Pending {
            write: Queued::Title(title),
            ..
        }) = draft.queued
        {
            // A task's title is written against whatever it reads now, so a reopened draft would
            // overwrite the outside change on its next commit: offer it for copying instead.
            self.next_edit += 1;
            let edit = self.next_edit;
            self.hold_recovered_draft(id, title, edit);
            cx.notify();
            return;
        }
        if let Some(pending) = draft.queued.take() {
            draft.target = pending.target;
            draft.anchor = pending.anchor;
            draft.fresh = pending.fresh;
        }
        let open_empty = editor.block.as_ref().is_some_and(|open| {
            !matches!(open.target, BlockTarget::Entry(_)) && open.input.read(cx).value().is_empty()
        });
        if open_empty {
            editor.block = None;
        } else {
            self.close_block(cx);
        }
        if let Some(editor) = &mut self.editor {
            editor.block = Some(draft);
        }
        cx.notify();
    }

    /// Queue the writes the open block's text asks for.
    ///
    /// Answers where the block now is, or `None` when there is no block any more: a new block left
    /// empty, or an emptied one that was deleted.
    fn commit_block(&mut self, cx: &mut Context<Self>) -> Option<Committed> {
        let draft = self.editor.as_ref()?.block.as_ref()?;
        let text = draft.input.read(cx).value().to_string();
        let (owner, target, anchor, level, task, fresh) = (
            draft.owner.clone(),
            draft.target.clone(),
            draft.anchor.clone(),
            draft.level,
            draft.task.clone(),
            draft.fresh,
        );
        let (index, written) = match target {
            BlockTarget::Entry(index) => {
                if let Some(task) = task {
                    let current = self.tasks[self.task_index(&task)?].editable_text();
                    let title = text.trim();
                    if !title.is_empty() && title != current {
                        self.queue_block_write(task, Change::Title(title.to_owned()), cx);
                        // The block's own text is the title's line with the title replaced.
                        let anchor = anchor.replacen(&current, title, 1);
                        self.set_draft(BlockTarget::Entry(index), anchor, fresh);
                    }
                    return Some(Committed {
                        index,
                        text: title.to_owned(),
                        level,
                        fresh,
                    });
                }
                // Logseq drops the spaces around a bullet's text, so the saved text matches it.
                let text = text.trim().to_owned();
                if text == anchor {
                    return Some(Committed {
                        index,
                        text,
                        level,
                        fresh,
                    });
                }
                let at = BlockAt {
                    index,
                    text: anchor,
                };
                if text.trim().is_empty() && (fresh || !self.has_children(&owner, index)) {
                    self.queue_edit(owner, Change::Block(BlockEdit::Remove(at)), cx);
                    return None;
                }
                self.queue_block_write(owner, Change::Block(BlockEdit::Text(at, text.clone())), cx);
                self.set_draft(BlockTarget::Entry(index), text.clone(), fresh);
                return Some(Committed {
                    index,
                    text,
                    level,
                    fresh,
                });
            }
            BlockTarget::After(index) => {
                let line = one_line(&text);
                if line.is_empty() {
                    return None;
                }
                let children = if fresh {
                    0
                } else {
                    self.descendants(&owner, index)
                };
                self.queue_block_write(
                    owner,
                    Change::Block(BlockEdit::InsertAfter(
                        BlockAt {
                            index,
                            text: anchor,
                        },
                        line.clone(),
                    )),
                    cx,
                );
                (index + 1 + children, line)
            }
            BlockTarget::Append => {
                let line = one_line(&text);
                if line.is_empty() {
                    return None;
                }
                let index = self.tasks[self.task_index(&owner)?].outline().len();
                self.queue_block_write(owner, Change::Block(BlockEdit::Append(line.clone())), cx);
                (index, line)
            }
        };
        self.set_draft(BlockTarget::Entry(index), written.clone(), true);
        Some(Committed {
            index,
            text: written,
            level,
            fresh: true,
        })
    }

    /// Queue a write of the open draft's text, remembering where the draft stood before it.
    fn queue_block_write(&mut self, id: TaskId, change: Change, cx: &mut Context<Self>) {
        if let Some(draft) = self
            .editor
            .as_mut()
            .and_then(|editor| editor.block.as_mut())
            && let Some(write) = Queued::of(&change)
        {
            draft.queued = Some(Pending {
                id: id.clone(),
                write,
                target: draft.target.clone(),
                anchor: draft.anchor.clone(),
                fresh: draft.fresh,
            });
        }
        self.queue_edit(id, change, cx);
    }

    fn set_draft(&mut self, target: BlockTarget, anchor: String, fresh: bool) {
        if let Some(draft) = self
            .editor
            .as_mut()
            .and_then(|editor| editor.block.as_mut())
        {
            draft.target = target;
            draft.anchor = anchor;
            draft.fresh = fresh;
        }
    }

    fn descendants(&self, owner: &TaskId, index: usize) -> usize {
        let Some(task) = self.task_index(owner).map(|task| &self.tasks[task]) else {
            return 0;
        };
        let outline = task.outline();
        let Some(level) = outline.get(index).map(|entry| entry.bullet().level()) else {
            return 0;
        };
        outline[index + 1..]
            .iter()
            .take_while(|entry| entry.bullet().level() > level)
            .count()
    }

    /// Escape closes the block's editor before the Zoom page sees it.
    pub(super) fn block_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let modifiers = event.keystroke.modifiers;
        event.keystroke.key == "escape"
            && !modifiers.modified()
            && self.block_key(BlockKey::Escape, window, cx)
    }

    /// An outliner key action: one the open block cannot take goes on to the text input.
    pub(super) fn block_action(
        &mut self,
        key: BlockKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.block_key(key, window, cx) {
            cx.propagate();
        }
    }

    fn block_key(&mut self, key: BlockKey, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(draft) = self
            .editor
            .as_ref()
            .and_then(|editor| editor.block.as_ref())
        else {
            return false;
        };
        if !draft.input.read(cx).focus_handle(cx).is_focused(window) {
            return false;
        }
        let owner = draft.owner.clone();
        let empty = draft.input.read(cx).value().is_empty();
        let entry = match draft.target {
            BlockTarget::Entry(index) => Some(index),
            _ => None,
        };
        match key {
            BlockKey::Enter => {
                if let Some(block) = self.commit_block(cx)
                    && !block.text.trim().is_empty()
                {
                    let anchor = self.draft_anchor();
                    let fresh = block.fresh || !self.has_children(&owner, block.index);
                    self.park_block();
                    self.open_block(
                        owner,
                        BlockTarget::After(block.index),
                        anchor,
                        block.level,
                        None,
                        fresh,
                        "",
                        window,
                        cx,
                    );
                }
            }
            BlockKey::Indent | BlockKey::Outdent => {
                let Some(block) = self.commit_block(cx) else {
                    return true;
                };
                let at = BlockAt {
                    index: block.index,
                    text: self.draft_anchor(),
                };
                if matches!(key, BlockKey::Outdent) {
                    if block.level > 1 {
                        self.queue_edit(owner, Change::Block(BlockEdit::Outdent(at)), cx);
                        self.park_block();
                        window.focus(&self.focus, cx);
                    }
                } else if block.fresh || self.previous_sibling(&owner, block.index).is_some() {
                    let under_task = !block.fresh
                        && self
                            .previous_sibling(&owner, block.index)
                            .is_some_and(|sibling| sibling.task().is_some());
                    self.queue_edit(owner, Change::Block(BlockEdit::Indent(at)), cx);
                    if under_task {
                        self.park_block();
                        window.focus(&self.focus, cx);
                    } else if let Some(draft) = self
                        .editor
                        .as_mut()
                        .and_then(|editor| editor.block.as_mut())
                    {
                        draft.level += 1;
                    }
                }
            }
            BlockKey::Backspace if empty => match entry {
                Some(index) if !self.has_children(&owner, index) || self.draft_fresh() => {
                    let at = BlockAt {
                        index,
                        text: self.draft_anchor(),
                    };
                    let task = self
                        .editor
                        .as_ref()
                        .and_then(|editor| editor.block.as_ref())
                        .and_then(|draft| draft.task.clone());
                    if task.is_some() {
                        return false;
                    }
                    let fresh = self.draft_fresh();
                    self.drop_block();
                    self.queue_edit(owner.clone(), Change::Block(BlockEdit::Remove(at)), cx);
                    if index > 0 && !fresh {
                        self.edit_block(owner, BlockTarget::Entry(index - 1), window, cx);
                    } else {
                        window.focus(&self.focus, cx);
                    }
                }
                Some(_) => return false,
                None => {
                    self.drop_block();
                    window.focus(&self.focus, cx);
                }
            },
            BlockKey::Escape => {
                self.close_block(cx);
                window.focus(&self.focus, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn previous_sibling(&self, owner: &TaskId, index: usize) -> Option<&OutlineEntry> {
        let outline = self.tasks[self.task_index(owner)?].outline();
        let level = outline.get(index)?.bullet().level();
        outline[..index]
            .iter()
            .rev()
            .take_while(|entry| entry.bullet().level() >= level)
            .find(|entry| entry.bullet().level() == level)
    }

    fn draft_anchor(&self) -> String {
        self.editor
            .as_ref()
            .and_then(|editor| editor.block.as_ref())
            .map(|draft| draft.anchor.clone())
            .unwrap_or_default()
    }

    fn draft_fresh(&self) -> bool {
        self.editor
            .as_ref()
            .and_then(|editor| editor.block.as_ref())
            .is_some_and(|draft| draft.fresh)
    }

    /// Whether a parked draft still waits on a write, other than `except`'s.
    pub(super) fn drafts_waiting(&self, except: Option<(&TaskId, &Queued)>) -> bool {
        self.editor.as_ref().is_some_and(|editor| {
            editor.parked.iter().any(|draft| {
                draft.queued.as_ref().is_some_and(|pending| {
                    except.is_none_or(|(id, write)| &pending.id != id || &pending.write != write)
                })
            })
        })
    }

    /// Whether the Zoom holds an outline draft that is still being typed or waiting for its write.
    pub(super) fn has_outline_draft(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|editor| editor.block.is_some() || !editor.parked.is_empty())
    }

    /// Stop writing a held draft's task: a refused title write that is already queued would land
    /// behind the click that dismisses the draft, unless the writer stopped it first. A block
    /// still editing that task forgets the write it queued.
    pub(super) fn drop_queued_title(&mut self, task: &TaskId, cx: &mut Context<Self>) {
        self.pending.retain(|command| {
            !matches!(command, Command::Edit { id, change: Change::Title(_) } if id == task)
        });
        let dropped = self
            .editor
            .as_mut()
            .and_then(|editor| editor.block.as_mut())
            .filter(|draft| draft.task.as_ref() == Some(task))
            .and_then(|draft| draft.queued.take())
            .is_some_and(|pending| matches!(pending.write, Queued::Title(_)));
        if dropped {
            cx.notify();
        }
    }

    /// A title write gave an idless subtask a new id: its drafts follow it.
    pub(super) fn retarget_block_drafts(&mut self, from: &TaskId, to: &TaskId) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        for draft in editor.block.iter_mut().chain(editor.parked.iter_mut()) {
            if draft.task.as_ref() == Some(from) {
                draft.task = Some(to.clone());
            }
        }
    }

    /// Logseq changed the subtask the open block retitles. Its title is written against what it
    /// reads now, so the block closes and typed text is offered for copying instead. `written` is
    /// a task whose change was this app's own write.
    pub(super) fn close_stale_task_block(
        &mut self,
        tasks: &[Task],
        written: Option<&TaskId>,
        cx: &Context<Self>,
    ) {
        let Some(draft) = self
            .editor
            .as_ref()
            .and_then(|editor| editor.block.as_ref())
        else {
            return;
        };
        let Some(id) = draft
            .task
            .as_ref()
            .filter(|id| Some(*id) != written)
            .cloned()
        else {
            return;
        };
        let Some(previous) = self.tasks.iter().find(|task| task.id() == &id) else {
            return;
        };
        if tasks
            .iter()
            .find(|task| task.id() == &id)
            .is_some_and(|task| previous.same_text(task))
        {
            return;
        }
        let typed = draft.input.read(cx).value().trim().to_owned();
        let unsaved = typed != previous.editable_text();
        self.drop_block();
        if unsaved {
            self.next_edit += 1;
            let edit = self.next_edit;
            self.hold_recovered_draft(&id, typed, edit);
        }
    }

    /// Close the editor without writing what it holds.
    fn drop_block(&mut self) {
        if let Some(editor) = &mut self.editor {
            editor.block = None;
        }
    }
}

/// A new block is one line: Logseq writes a pasted line break as a block of its own.
fn one_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
