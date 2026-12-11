//! # Dioxus uses a scheduler to run queued work in the correct order.
//!
//! ## Goals
//! We try to prevent three different situations:
//! 1. Running queued work after it could be dropped. Related issues (<https://github.com/DioxusLabs/dioxus/pull/1993>)
//!
//! User code often assumes that this property is true. For example, if this code reruns the child component after signal is changed to None, it will panic
//! ```rust, ignore
//! fn ParentComponent() -> Element {
//!     let signal: Signal<Option<i32>> = use_signal(None);
//!
//!     rsx! {
//!         if signal.read().is_some() {
//!             ChildComponent { signal }
//!         }
//!     }
//! }
//!
//! #[component]
//! fn ChildComponent(signal: WriteSignal<Option<i32>>) -> Element {
//!     // It feels safe to assume that signal is some because the parent component checked that it was some
//!     rsx! { "{signal.read().unwrap()}" }
//! }
//! ```
//!
//! 2. Running effects before the dom is updated. Related issues (<https://github.com/DioxusLabs/dioxus/issues/2307>)
//!
//! Effects can be used to run code that accesses the DOM directly. They should only run when the DOM is in an updated state. If they are run with an out of date version of the DOM, unexpected behavior can occur.
//! ```rust, ignore
//! #[dioxus::js(r#"(id) => { document.getElementById(id).innerHTML = "Hello World"; }"#)]
//! async fn greet(id: String) -> Result<(), JsCallError>;
//!
//! fn EffectComponent() -> Element {
//!     let id = use_signal(0);
//!     use_effect(move || {
//!         let id = id.to_string();
//!         // This will fail if the id is not written to the DOM before the effect is run
//!         spawn(async move { greet(id).await.unwrap() });
//!     });
//!
//!     rsx! {
//!         div { id: "{id}" }
//!     }
//! }
//! ```
//!
//! 3. Observing out of date state. Related issues (<https://github.com/DioxusLabs/dioxus/issues/1935>)
//!
//! Where ever possible, updates should happen in an order that makes it impossible to observe an out of date state.
//! ```rust, ignore
//! fn OutOfDateComponent() -> Element {
//!     let id = use_signal(0);
//!     // When you read memo, it should **always** be two times the value of id
//!     let memo = use_memo(move || id() * 2);
//!     assert_eq!(memo(), id() * 2);
//!
//!     // This should be true even if you update the value of id in the middle of the component
//!     id += 1;
//!     assert_eq!(memo(), id() * 2);
//!
//!     rsx! {
//!         div { id: "{id}" }
//!     }
//! }
//! ```
//!
//! ## Implementation
//!
//! There are three different types of queued work that can be run by the virtualdom:
//! 1. Dirty Scopes:
//!    Description: When a scope is marked dirty, a rerun of the scope will be scheduled. This will cause the scope to rerun and update the DOM if any changes are detected during the diffing phase.
//!    Priority: These are the highest priority tasks. Dirty scopes will be rerun in order from the scope closest to the root to the scope furthest from the root. We follow this order to ensure that if a higher component reruns and drops a lower component, the lower component will not be run after it should be dropped.
//!
//! 2. Tasks:
//!    Description: Futures spawned in the dioxus runtime each have an unique task id. When the waker for that future is called, the task is rerun.
//!    Priority: These are the second highest priority tasks. They are run after all other dirty scopes have been resolved because those dirty scopes may cause children (and the tasks those children own) to drop which should cancel the futures.
//!
//! 3. Effects:
//!    Description: Effects should always run after all changes to the DOM have been applied.
//!    Priority: These are the lowest priority tasks in the scheduler. They are run after all other dirty scopes and futures have been resolved. Other tasks may cause components to rerun, which would update the DOM. These effects should only run after the DOM has been updated.

use crate::ScopeId;
use crate::Task;
use crate::VirtualDom;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::hash::Hash;

#[derive(Debug, Clone, Copy, Eq)]
pub struct ScopeOrder {
    pub(crate) height: u32,
    pub(crate) id: ScopeId,
}

impl ScopeOrder {
    pub fn new(height: u32, id: ScopeId) -> Self {
        Self { height, id }
    }
}

impl PartialEq for ScopeOrder {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl PartialOrd for ScopeOrder {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ScopeOrder {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.height.cmp(&other.height).then(self.id.cmp(&other.id))
    }
}

impl Hash for ScopeOrder {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}

/// Scopes in scheduling order, without duplicates: the dirty scope, task and effect queues.
///
/// A binary heap rather than a `BTreeSet`, which costs about 6 KB of wasm, with the same O(log n)
/// operations. `queued` holds each queued scope's height plus one, indexed by scope id, so removal
/// only clears that slot and the heap skips entries that no longer match it when they surface.
#[derive(Default)]
pub(crate) struct ScopeQueue {
    heap: BinaryHeap<Reverse<ScopeOrder>>,
    queued: Vec<u32>,
    len: usize,
}

impl ScopeQueue {
    fn is_queued(&self, order: &ScopeOrder) -> bool {
        self.queued.get(order.id.index()) == Some(&(order.height + 1))
    }

    /// Add a scope, returning false if it was already queued.
    pub(crate) fn insert(&mut self, order: ScopeOrder) -> bool {
        let index = order.id.index();
        if index >= self.queued.len() {
            self.queued.resize(index + 1, 0);
        }
        if self.queued[index] == order.height + 1 {
            return false;
        }
        if self.queued[index] == 0 {
            self.len += 1;
        }
        self.queued[index] = order.height + 1;
        self.heap.push(Reverse(order));
        true
    }

    /// Remove a scope, returning false if it was not queued.
    pub(crate) fn remove(&mut self, order: &ScopeOrder) -> bool {
        self.take(order).is_some()
    }

    pub(crate) fn take(&mut self, order: &ScopeOrder) -> Option<ScopeOrder> {
        if !self.is_queued(order) {
            return None;
        }
        self.queued[order.id.index()] = 0;
        self.len -= 1;
        Some(*order)
    }

    /// The first queued scope. Takes `&mut self` to drop removed entries from the top of the heap.
    pub(crate) fn first(&mut self) -> Option<&ScopeOrder> {
        while let Some(Reverse(top)) = self.heap.peek() {
            if self.is_queued(top) {
                break;
            }
            self.heap.pop();
        }
        self.heap.peek().map(|Reverse(top)| top)
    }

    pub(crate) fn pop_first(&mut self) -> Option<ScopeOrder> {
        while let Some(Reverse(top)) = self.heap.pop() {
            if self.take(&top).is_some() {
                return Some(top);
            }
        }
        None
    }

    /// The first queued scope that matches `predicate`.
    pub(crate) fn first_where(
        &self,
        mut predicate: impl FnMut(&ScopeOrder) -> bool,
    ) -> Option<ScopeOrder> {
        self.heap
            .iter()
            .map(|Reverse(order)| *order)
            .filter(|order| self.is_queued(order) && predicate(order))
            .min()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub(crate) fn clear(&mut self) {
        self.heap.clear();
        self.queued.clear();
        self.len = 0;
    }
}

impl VirtualDom {
    fn scope_order(&self, id: ScopeId) -> Option<ScopeOrder> {
        self.runtime
            .try_get_state(id)
            .map(|scope| ScopeOrder::new(scope.height(), id))
    }

    /// Queue a task to be polled
    pub(crate) fn queue_task(&mut self, task: Task, order: ScopeOrder) {
        let Some(scope) = self.runtime.try_get_state(order.id) else {
            return;
        };
        let mut tasks = scope.dirty_tasks.borrow_mut();
        if !tasks.contains(&task) {
            tasks.push_back(task);
        }
        self.runtime.dirty_tasks.borrow_mut().insert(order);
    }

    /// Queue a scope to be rerendered
    pub(crate) fn queue_scope(&mut self, id: ScopeId) -> bool {
        let Some(order) = self.scope_order(id) else {
            return false;
        };

        self.dirty_scopes.insert(order)
    }

    /// Remove a scope from the rerender queue
    pub(crate) fn mark_clean(&mut self, id: ScopeId) -> bool {
        self.scope_order(id)
            .is_some_and(|order| self.dirty_scopes.remove(&order))
    }

    /// Pop the highest-priority dirty scope below `ancestor`.
    pub(crate) fn pop_dirty_descendant_scope(&mut self, ancestor: ScopeId) -> Option<ScopeOrder> {
        let order = self
            .dirty_scopes
            .first_where(|order| self.runtime.is_descendant_of(order.id, ancestor))?;
        self.dirty_scopes.take(&order)
    }

    /// Check if there are any dirty scopes
    pub(crate) fn has_dirty_scopes(&self) -> bool {
        !self.dirty_scopes.is_empty()
    }

    /// Take the top task from the highest scope
    pub(crate) fn pop_task(&mut self) -> Option<Task> {
        let mut dirty_tasks = self.runtime.dirty_tasks.borrow_mut();
        let order = *dirty_tasks.first()?;

        // The scope that owns the task should still exist. We can't just ignore the task if the scope doesn't exist
        // because the scope id may have been reallocated
        debug_assert!(self.scopes.contains(order.id.index()));

        let scope = self.runtime.get_state(order.id);
        let mut tasks = scope.dirty_tasks.borrow_mut();
        let task = tasks.pop_front();
        if tasks.is_empty() {
            dirty_tasks.remove(&order);
        }
        task
    }

    /// Take the effects queued on the highest scope. This should only be called if there are no pending scope reruns or tasks.
    pub(crate) fn pop_effects(&mut self) -> Option<Vec<Box<dyn FnOnce()>>> {
        let order = self.runtime.pending_effects.borrow_mut().pop_first()?;

        // The scope that owns the effect should still exist. We can't just ignore the effect if the scope doesn't exist
        // because the scope id may have been reallocated.
        debug_assert!(self.scopes.contains(order.id.index()));

        Some(self.runtime.get_state(order.id).pending_effects.take())
    }

    /// Take any work from the highest scope. This may include rerunning the scope and/or running tasks
    pub(crate) fn pop_work(&mut self) -> Option<Work> {
        let dirty_scope = self.dirty_scopes.first().copied();
        // Make sure the top dirty scope is valid
        #[cfg(debug_assertions)]
        if let Some(scope) = dirty_scope.as_ref() {
            assert!(self.scopes.contains(scope.id.index()));
        }

        let dirty_task = self.runtime.dirty_tasks.borrow_mut().first().copied();

        match (dirty_scope, dirty_task) {
            (Some(scope), Some(task)) => match scope.cmp(&task) {
                std::cmp::Ordering::Less => {
                    let scope = self.dirty_scopes.pop_first().unwrap();
                    Some(Work::RerunScope(scope))
                }
                std::cmp::Ordering::Equal | std::cmp::Ordering::Greater => {
                    Some(Work::PollTask(self.pop_task().unwrap()))
                }
            },
            (Some(_), None) => {
                let scope = self.dirty_scopes.pop_first().unwrap();
                Some(Work::RerunScope(scope))
            }
            (None, Some(_)) => Some(Work::PollTask(self.pop_task().unwrap())),
            (None, None) => None,
        }
    }
}

#[derive(Debug)]
pub(crate) enum Work {
    RerunScope(ScopeOrder),
    PollTask(Task),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(height: u32, id: usize) -> ScopeOrder {
        ScopeOrder::new(height, ScopeId::new(id))
    }

    fn drain(queue: &mut ScopeQueue) -> Vec<(u32, usize)> {
        std::iter::from_fn(|| queue.pop_first())
            .map(|order| (order.height, order.id.index()))
            .collect()
    }

    #[test]
    fn pops_by_height_then_id_without_duplicates() {
        let mut queue = ScopeQueue::default();
        for (height, id) in [(3, 9), (1, 4), (3, 2), (2, 7), (1, 4), (1, 1)] {
            queue.insert(order(height, id));
        }
        assert!(!queue.insert(order(3, 9)));
        assert_eq!(queue.first().copied(), Some(order(1, 1)));
        assert_eq!(drain(&mut queue), [(1, 1), (1, 4), (2, 7), (3, 2), (3, 9)]);
        assert!(queue.is_empty());
    }

    #[test]
    fn removed_scopes_are_skipped_and_can_return() {
        let mut queue = ScopeQueue::default();
        queue.insert(order(1, 1));
        queue.insert(order(2, 2));
        queue.insert(order(3, 3));
        assert!(queue.remove(&order(1, 1)));
        assert!(!queue.remove(&order(1, 1)));
        assert_eq!(queue.take(&order(3, 3)), Some(order(3, 3)));
        assert_eq!(queue.first().copied(), Some(order(2, 2)));

        // Removed and queued again: one entry, at its place in the order.
        assert!(queue.insert(order(1, 1)));
        assert!(queue.remove(&order(1, 1)));
        assert!(queue.insert(order(1, 1)));
        assert_eq!(drain(&mut queue), [(1, 1), (2, 2)]);
    }

    #[test]
    fn reused_ids_take_their_new_height() {
        let mut queue = ScopeQueue::default();
        queue.insert(order(1, 5));
        queue.insert(order(2, 6));
        // Scope 5 was dropped without being dequeued, and its id reused deeper in the tree.
        queue.insert(order(4, 5));
        assert!(!queue.remove(&order(1, 5)));
        assert_eq!(drain(&mut queue), [(2, 6), (4, 5)]);
    }

    #[test]
    fn first_where_finds_the_earliest_match() {
        let mut queue = ScopeQueue::default();
        for (height, id) in [(1, 1), (2, 2), (2, 3), (3, 4)] {
            queue.insert(order(height, id));
        }
        queue.remove(&order(2, 2));
        let odd = queue.first_where(|order| order.id.index() % 2 == 1);
        assert_eq!(odd, Some(order(1, 1)));
        let deep = queue.first_where(|order| order.height > 1);
        assert_eq!(deep, Some(order(2, 3)));
        assert_eq!(queue.first_where(|order| order.height > 9), None);
    }
}
