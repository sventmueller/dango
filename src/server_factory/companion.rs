//! The iPhone's calls about orders (E254) against the server's runtime (E289), which the hub's bridge makes from its
//! own threads: each hops to the main thread, where the runtime lives, and reads or steers the orders as the app did.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use dispatch2::MainThreadBound;
use ide_core::explain::Explained;
use ide_server::factory::{OrderAnswer, OrderCall};
use objc2::MainThreadMarker;

use super::ServerFactory;
use crate::order_core::{self, gone};

/// Answers `call` about the orders of `root` on the main thread.
pub(super) fn answer(
    factory: Arc<MainThreadBound<std::rc::Weak<ServerFactory>>>,
    root: PathBuf,
    call: OrderCall,
    answer: Box<dyn FnOnce(Option<OrderAnswer>) + Send>,
) {
    ide_core::main_thread::main_soon(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            return answer(None);
        };
        let Some(factory) = factory.get(mtm).upgrade() else {
            return answer(None);
        };
        answer(orders(&factory, &root, call));
    });
}

/// The answer to `call` about the orders of `root`, `None` while the factory does not run for the folder.
pub(super) fn orders(factory: &ServerFactory, root: &Path, call: OrderCall) -> Option<OrderAnswer> {
    let leitstand = &factory.leitstand;
    if !leitstand.has(root) {
        return None;
    }
    let order = |workspace: &str, session: &str| {
        order_core::order_of(leitstand, root, workspace, session).ok_or_else(|| Explained(gone()))
    };
    Some(match call {
        OrderCall::Sessions { workspace } => OrderAnswer::Sessions(order_core::sessions(leitstand, root, &workspace)),
        OrderCall::View { workspace, session } => {
            detail(order(&workspace, &session).and_then(|id| order_core::view(leitstand, root, &id)))
        }
        OrderCall::Diff {
            workspace,
            session,
            file,
        } => detail(order(&workspace, &session).and_then(|id| order_core::diff(leitstand, root, &id, &file))),
        OrderCall::Act {
            workspace,
            session,
            act,
        } => done(order(&workspace, &session).and_then(|id| order_core::act(factory, root, &id, &act))),
        OrderCall::New(text) => done(order_core::new_order(factory, root, &text)),
    })
}

fn detail(detail: Result<ide_companion::Detail, Explained>) -> OrderAnswer {
    match detail {
        Ok(detail) => OrderAnswer::Detail(detail),
        Err(Explained(why)) => OrderAnswer::Refused(why),
    }
}

fn done(done: Result<(), Explained>) -> OrderAnswer {
    match done {
        Ok(()) => OrderAnswer::Done,
        Err(Explained(why)) => OrderAnswer::Refused(why),
    }
}

#[cfg(test)]
mod tests {
    use ide_companion::{Detail, TextTail};

    use super::*;

    #[test]
    fn a_read_detail_goes_to_the_iphone_and_a_failure_with_its_words() {
        let tail = Detail::Text(TextTail::of("log", vec!["line".to_owned()], 10));
        assert_eq!(detail(Ok(tail.clone())), OrderAnswer::Detail(tail));
        assert_eq!(
            detail(Err(Explained("gone".to_owned()))),
            OrderAnswer::Refused("gone".to_owned())
        );
    }

    #[test]
    fn a_done_step_says_so_and_a_refused_one_says_why() {
        assert_eq!(done(Ok(())), OrderAnswer::Done);
        assert_eq!(
            done(Err(Explained("not trusted".to_owned()))),
            OrderAnswer::Refused("not trusted".to_owned())
        );
    }

    #[test]
    fn a_folder_the_factory_does_not_run_has_no_answer() {
        let factory = ServerFactory {
            leitstand: ide_leitstand::Leitstand::default(),
            served: ide_leitstand::wire::Served::default(),
            hub: ide_server::Hub::new("9.9.9", |_| {}),
            notifier: Arc::new(ide_agent_host::notify::Logged),
            attached: std::cell::RefCell::default(),
        };
        let call = OrderCall::Sessions {
            workspace: "w".to_owned(),
        };
        assert_eq!(orders(&factory, Path::new("/nowhere"), call), None);
    }
}
