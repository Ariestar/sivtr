//! Thread-scoped human interaction for ACP requests.
//!
//! A host runs agent work inside [`with_interaction`] so the client can ask its
//! permission hook about `session/request_permission` requests and observe a
//! cancellation flag while blocked on the agent.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::Result;
use serde_json::{json, Value};

type PermissionHook = dyn Fn(&Value) -> Result<Option<String>>;

struct Interaction {
    ended: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    permission: Rc<PermissionHook>,
}

thread_local! {
    static INTERACTION: RefCell<Option<Interaction>> = const { RefCell::new(None) };
}

struct ScopeGuard {
    previous: Option<Interaction>,
}

impl Drop for ScopeGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        let _ = INTERACTION.try_with(|slot| {
            *slot.borrow_mut() = previous;
        });
    }
}

/// Run `work` with thread-scoped ACP cancellation and permission handling.
///
/// `permission` receives the `session/request_permission` params JSON and
/// returns the selected `optionId`, or `None` to answer `cancelled`. The
/// selection is validated against the request's original `options`; unknown
/// ids fall back to denial. Without a hook, permission requests remain denied.
/// The previous scope is restored when `work` returns or unwinds.
pub fn with_interaction<T>(
    cancel: Arc<AtomicBool>,
    permission: impl Fn(&Value) -> Result<Option<String>> + 'static,
    work: impl FnOnce() -> T,
) -> T {
    let interaction = Interaction {
        ended: Arc::new(AtomicBool::new(false)),
        cancel,
        permission: Rc::new(permission),
    };
    let previous = INTERACTION.with(|slot| slot.borrow_mut().replace(interaction));
    let _guard = ScopeGuard { previous };
    work()
}

fn current() -> Option<(Arc<AtomicBool>, Rc<PermissionHook>)> {
    INTERACTION.with(|slot| {
        slot.borrow().as_ref().map(|interaction| {
            (
                Arc::clone(&interaction.cancel),
                Rc::clone(&interaction.permission),
            )
        })
    })
}

pub(super) fn end_flag() -> Option<Arc<AtomicBool>> {
    INTERACTION.with(|slot| slot.borrow().as_ref().map(|scope| scope.ended.clone()))
}

/// A blocking permission hook must return when the requesting process exits or times out.
pub fn interaction_ended() -> bool {
    end_flag().is_some_and(|flag| flag.load(Ordering::Acquire))
}

/// Cancellation flag of the current thread's interaction scope, if any.
pub(crate) fn cancel_flag() -> Option<Arc<AtomicBool>> {
    INTERACTION.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|interaction| Arc::clone(&interaction.cancel))
    })
}

/// Whether the current thread's interaction scope has been cancelled.
pub(crate) fn is_cancelled() -> bool {
    cancel_flag().is_some_and(|cancel| cancel.load(Ordering::SeqCst))
}

/// Build the ACP result for a `session/request_permission` request.
pub(crate) fn permission_result(params: &Value) -> Result<Value> {
    let Some((cancel, permission)) = current() else {
        return Ok(if params["sivtrDecision"] == true {
            cancelled_result()
        } else {
            deny_result(params)
        });
    };
    if cancel.load(Ordering::SeqCst) {
        return Ok(cancelled_result());
    }
    let selection = permission(params)?;
    if cancel.load(Ordering::SeqCst) {
        return Ok(cancelled_result());
    }
    Ok(match selection {
        None => cancelled_result(),
        Some(option_id) if has_option(params, &option_id) => selected_result(&option_id),
        Some(_) => deny_result(params),
    })
}

fn has_option(params: &Value, option_id: &str) -> bool {
    params
        .get("options")
        .and_then(Value::as_array)
        .is_some_and(|options| {
            options
                .iter()
                .any(|option| option.get("optionId").and_then(Value::as_str) == Some(option_id))
        })
}

fn selected_result(option_id: &str) -> Value {
    json!({ "outcome": { "outcome": "selected", "optionId": option_id } })
}

fn cancelled_result() -> Value {
    json!({ "outcome": { "outcome": "cancelled" } })
}

fn deny_result(params: &Value) -> Value {
    let reject = params
        .get("options")
        .and_then(Value::as_array)
        .and_then(|options| {
            options.iter().find(|option| {
                option
                    .get("kind")
                    .and_then(Value::as_str)
                    .is_some_and(|kind| kind.starts_with("reject"))
            })
        });
    if let Some(option_id) = reject
        .and_then(|option| option.get("optionId"))
        .and_then(Value::as_str)
    {
        selected_result(option_id)
    } else {
        cancelled_result()
    }
}
