//! The visible notifications: permission to show them, the buttons that allow or refuse an agent's request from the
//! notification itself (E251), and the screen a tap on one opens.

use block2::RcBlock;
use dispatch2::{DispatchQueue, MainThreadBound};
use ide_cloud::{Value, fields_of_push, record_of_push};
use ide_companion::{ASK_ALLOW, ASK_CATEGORY, ASK_DENY, ASK_ENTRY, ASK_TOKEN, Action, Notice, WAIT_SESSION};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{Bool, ProtocolObject};
use objc2_foundation::{NSArray, NSError, NSSet, NSString};
use objc2_ui_kit::{UIApplication, UINavigationController, UIWindowScene};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification, UNNotificationAction,
    UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions, UNNotificationRequest,
    UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use splat_i18n::{t, tf};

use crate::app::with_cloud;
use crate::appearance::{guarded, ns};
use crate::link;
use crate::workspaces::WorkspacesController;

/// The identifier of the button that allows a request once.
const ALLOW: &str = "ask-allow";
/// The identifier of the button that refuses it.
const DENY: &str = "ask-deny";

/// Makes `delegate` hear about notifications, gives requests for permission their buttons and asks once for
/// permission to show notifications; iOS asks the user only the first time.
pub(crate) fn ask(delegate: &ProtocolObject<dyn UNUserNotificationCenterDelegate>) {
    let center = UNUserNotificationCenter::currentNotificationCenter();
    center.setDelegate(Some(delegate));
    center.setNotificationCategories(&NSSet::from_retained_slice(&[ask_category()]));
    let done = RcBlock::new(|granted: Bool, error: *mut NSError| {
        // SAFETY: UserNotifications passes nil or an error that stays valid for the call.
        let why = unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
        eprintln!("companion: notifications allowed {} {why:?}", granted.as_bool());
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &done,
    );
}

/// „Erlauben“ once, which needs the iPhone unlocked, and „Ablehnen“; „Immer erlauben“ is not offered (E251).
fn ask_category() -> Retained<UNNotificationCategory> {
    let allow = UNNotificationAction::actionWithIdentifier_title_options(
        &ns(ALLOW),
        &ns(t("Erlauben")),
        UNNotificationActionOptions::AuthenticationRequired,
    );
    let deny = UNNotificationAction::actionWithIdentifier_title_options(
        &ns(DENY),
        &ns(t("Ablehnen")),
        UNNotificationActionOptions::Destructive,
    );
    UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
        &ns(ASK_CATEGORY),
        &NSArray::from_retained_slice(&[allow, deny]),
        &NSArray::new(),
        UNNotificationCategoryOptions::empty(),
    )
}

/// What the notification of `response` is about.
pub(crate) fn notice_of(response: &UNNotificationResponse) -> Option<Notice> {
    let info = response.notification().request().content().userInfo();
    Notice::of_record(&record_of_push(&info)?)
}

/// Answers the request of `response` when the user pressed one of its buttons, without opening the app; `done` runs
/// once the answer is stored or failed. `false` for any other response, which `done` is left to.
pub(crate) fn answer(mtm: MainThreadMarker, response: &UNNotificationResponse, done: RcBlock<dyn Fn()>) -> bool {
    let allow = match response.actionIdentifier().to_string().as_str() {
        ALLOW => true,
        DENY => false,
        _ => return false,
    };
    let content = response.notification().request().content();
    let title = content.title().to_string();
    let info = content.userInfo();
    let finish = MainThreadBound::new(done, mtm);
    let Some(record) = record_of_push(&info) else {
        failed(mtm, &title, finish);
        return true;
    };
    if let Some(action) = action_of(&fields_of_push(&info), allow, &record) {
        send(mtm, action, title, finish);
        return true;
    }
    let mut pending = Some((title, finish));
    with_cloud(mtm, |cloud| {
        let Some((title, finish)) = pending.take() else { return };
        let fields = [WAIT_SESSION, ASK_ENTRY, ASK_ALLOW, ASK_DENY, ASK_TOKEN];
        let name = record.clone();
        cloud.fetch(&record, &fields, move |found| {
            DispatchQueue::main().exec_async(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                match found {
                    // The Mac removed the record as the request no longer waits, so there is nothing to answer.
                    Ok(None) => finish.into_inner(mtm).call(()),
                    Ok(Some(fields)) => match action_of(&fields, allow, &name) {
                        Some(action) => send(mtm, action, title, finish),
                        None => failed(mtm, &title, finish),
                    },
                    Err(_) => failed(mtm, &title, finish),
                }
            });
        });
    });
    if let Some((title, finish)) = pending {
        eprintln!("companion: no iCloud for the answer");
        failed(mtm, &title, finish);
    }
    true
}

/// The answer that `fields` of `Ask` record `record` give, allowing when `allow`; `None` while one of them is missing.
/// A push carries no token, which the record's name holds as well.
fn action_of(fields: &[(String, Value)], allow: bool, record: &str) -> Option<Action> {
    let text = |key: &str| {
        fields.iter().find_map(|(k, v)| match v {
            Value::Text(text) if k == key => Some(text.clone()),
            _ => None,
        })
    };
    let entry = fields.iter().find_map(|(k, v)| match v {
        Value::Number(n) if k == ASK_ENTRY && *n >= 0.0 => Some(entry_id(*n)),
        _ => None,
    })?;
    let session = text(WAIT_SESSION)?;
    let named = (record.strip_prefix("wait-"))
        .and_then(|rest| rest.strip_prefix(session.as_str()))
        .and_then(|rest| rest.strip_prefix('-'))
        .map(str::to_owned);
    Some(Action::Answer {
        token: text(ASK_TOKEN).or(named).unwrap_or_default(),
        session,
        entry,
        choice: text(if allow { ASK_ALLOW } else { ASK_DENY })?,
        text: None,
        answers: Vec::new(),
    })
}

/// Writes `action` for the Mac, telling the user when it does not arrive for request `title`; `finish` runs after.
fn send(mtm: MainThreadMarker, action: Action, title: String, finish: MainThreadBound<RcBlock<dyn Fn()>>) {
    let mut pending = Some((title, finish));
    let here = crate::app::sender(mtm);
    with_cloud(mtm, |cloud| {
        let Some((title, finish)) = pending.take() else { return };
        link::send(cloud, here, action, Vec::new(), move |stored| {
            DispatchQueue::main().exec_async(move || {
                let Some(mtm) = MainThreadMarker::new() else { return };
                if let Err(why) = stored {
                    eprintln!("companion: answer not stored: {why}");
                    guarded((), || not_arrived(&title));
                }
                finish.into_inner(mtm).call(());
            });
        });
    });
    if let Some((title, finish)) = pending {
        eprintln!("companion: no iCloud for the answer");
        failed(mtm, &title, finish);
    }
}

fn failed(mtm: MainThreadMarker, title: &str, finish: MainThreadBound<RcBlock<dyn Fn()>>) {
    not_arrived(title);
    finish.into_inner(mtm).call(());
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "CloudKit keeps the entry id, a whole number, as a double"
)]
fn entry_id(n: f64) -> u64 {
    n as u64
}

/// Tells the user with a notice of its own that the answer to request `title` did not reach iCloud (R111).
fn not_arrived(title: &str) {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&ns(t("Antwort nicht angekommen")));
    content.setBody(&ns(&tf(
        "Die Antwort auf „{}“ kam nicht bei iCloud an. Die Anfrage wartet weiter; öffne die App, um zu antworten.",
        &[title],
    )));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &ns(&format!("not-arrived-{}", link::now())),
        &content,
        None,
    );
    UNUserNotificationCenter::currentNotificationCenter().addNotificationRequest_withCompletionHandler(&request, None);
}

/// Takes out of Notification Center the notices of requests that no longer wait (E283): for each session of
/// `open`, those of its requests whose token is not among the tokens given, all of them for an empty list.
pub(crate) fn withdraw(open: Vec<(String, Vec<String>)>) {
    if open.is_empty() {
        return;
    }
    let found = RcBlock::new(move |delivered: std::ptr::NonNull<NSArray<UNNotification>>| {
        // SAFETY: UserNotifications passes an array that stays valid for the call.
        let delivered = unsafe { delivered.as_ref() };
        let gone: Vec<Retained<NSString>> = (delivered.iter())
            .filter_map(|notification| {
                let request = notification.request();
                let record = record_of_push(&request.content().userInfo())?;
                stale(&record, &open).then(|| request.identifier())
            })
            .collect();
        if !gone.is_empty() {
            UNUserNotificationCenter::currentNotificationCenter()
                .removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&gone));
        }
    });
    UNUserNotificationCenter::currentNotificationCenter().getDeliveredNotificationsWithCompletionHandler(&found);
}

/// Whether `record` is the notice of a request of a session of `open` that is not among its open tokens.
fn stale(record: &str, open: &[(String, Vec<String>)]) -> bool {
    open.iter().any(|(session, tokens)| {
        (record.strip_prefix("wait-"))
            .and_then(|rest| rest.strip_prefix(session.as_str()))
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|token| !token.contains('-') && !tokens.iter().any(|open| open == token))
    })
}

/// Shows what `notice` is about over the workspace list; `false` while no window is there to show it in.
pub(crate) fn open(mtm: MainThreadMarker, notice: Notice) -> bool {
    let Some(navigation) = navigation(mtm) else {
        return false;
    };
    let root = navigation.viewControllers().firstObject();
    let Some(list) = root.as_deref().and_then(|r| r.downcast_ref::<WorkspacesController>()) else {
        return false;
    };
    list.open_notice(notice);
    true
}

fn navigation(mtm: MainThreadMarker) -> Option<Retained<UINavigationController>> {
    let scenes = UIApplication::sharedApplication(mtm).connectedScenes();
    scenes
        .iter()
        .filter_map(|scene| scene.downcast::<UIWindowScene>().ok())
        .flat_map(|scene| scene.windows().to_vec())
        .filter_map(|window| window.rootViewController())
        .find_map(|root| root.downcast::<UINavigationController>().ok())
}

#[cfg(test)]
mod tests {
    use ide_companion::wait_record;

    use super::*;

    #[test]
    fn only_the_notices_of_requests_that_no_longer_wait_go() {
        let open = vec![
            ("m-1".to_owned(), vec!["11".to_owned()]),
            ("m-3".to_owned(), Vec::new()),
        ];
        assert!(!stale(&wait_record("m-1", "11"), &open));
        assert!(stale(&wait_record("m-1", "12"), &open));
        assert!(stale(&wait_record("m-3", "5"), &open));
        assert!(
            !stale(&wait_record("m-1-2", "5"), &open),
            "another session that starts alike"
        );
        assert!(!stale(&wait_record("m-2", "5"), &open), "a session nobody looked at");
        assert!(!stale("done-m-3-5", &open));
    }

    #[test]
    fn an_answer_from_a_push_takes_its_token_from_the_record_name() {
        let fields = vec![
            (WAIT_SESSION.to_owned(), Value::Text("m-1".into())),
            (ASK_ENTRY.to_owned(), Value::Number(4.0)),
            (ASK_ALLOW.to_owned(), Value::Text("p0".into())),
        ];
        let token = |action: Option<Action>| match action {
            Some(Action::Answer { token, .. }) => Some(token),
            _ => None,
        };
        assert_eq!(
            token(action_of(&fields, true, &wait_record("m-1", "77"))).as_deref(),
            Some("77")
        );
        assert_eq!(
            token(action_of(&fields, false, &wait_record("m-1", "77"))),
            None,
            "the refusal is read from the record"
        );
        let mut read = fields;
        read.push((ASK_TOKEN.to_owned(), Value::Text("88".into())));
        assert_eq!(token(action_of(&read, true, "wait-m-1-77")).as_deref(), Some("88"));
    }
}
