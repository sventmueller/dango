//! Telling the user that a session finished or waits for them while they look elsewhere (I9): a notification, its
//! buttons, what hears of a click on one or of its dismissal, and which still show.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, define_class, msg_send};
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSArray, NSBundle, NSError, NSObjectProtocol, NSSet, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification, UNNotificationAction,
    UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions,
    UNNotificationDefaultActionIdentifier, UNNotificationDismissActionIdentifier, UNNotificationInterruptionLevel,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse, UNNotificationSettings,
    UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

use crate::util::{guarded, ns};

static ASKED: AtomicBool = AtomicBool::new(false);
static NOTIFIED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// What starts the identifier of a button's action, followed by its number from 1.
const BUTTON_PREFIX: &str = "button-";

/// Whether notifications may be posted: in a bundle, and not while the self-test runs, where macOS would ask for
/// permission with nobody at the Mac.
fn allowed() -> bool {
    NSBundle::mainBundle().bundleIdentifier().is_some() && std::env::var_os("IDE_SELFTEST").is_none()
}

/// Whether another app is in front.
pub fn app_in_background() -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    !NSApplication::sharedApplication(mtm).isActive()
}

/// The texts of a notification.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Message {
    /// The workspace it comes from.
    pub title: String,
    /// The tab it comes from; empty for none.
    pub subtitle: String,
    /// What happened.
    pub body: String,
}

/// How a notification comes besides its texts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Look {
    /// It comes without a sound.
    pub silent: bool,
    /// It comes without interrupting, as macOS shows passive notifications.
    pub passive: bool,
    /// The category registered with [`set_categories`] that gives it its buttons.
    pub category: Option<String>,
}

/// A kind of notification with buttons, or one whose dismissal macOS reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Category {
    /// What a notification names as its category.
    pub id: String,
    /// The titles of its buttons, which [`Response::Button`] counts from 1.
    pub buttons: Vec<String>,
    /// macOS tells when the user dismisses one.
    pub reports_dismissal: bool,
}

/// What the user did with a notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Response {
    /// A click on the notification.
    Opened,
    /// Its dismissal, which macOS reports only for a category that asks for it.
    Dismissed,
    /// One of its category's buttons, counted from 1.
    Button(usize),
}

/// Posts a notification; asks for permission the first time.
pub fn post(id: &str, message: &Message) {
    post_with(id, message, &Look::default(), || {});
}

/// Posts a notification as `look` says; `closed` hears, on any thread, that it will not show: at once where posting
/// is not allowed, else when macOS refuses it or does not allow the app notifications, which it then drops silently.
pub fn post_with(id: &str, message: &Message, look: &Look, closed: impl Fn() + Send + Sync + 'static) {
    NOTIFIED.fetch_add(1, Ordering::Relaxed);
    if !allowed() {
        closed();
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    if !ASKED.swap(true, Ordering::SeqCst) {
        let done = RcBlock::new(|_granted: Bool, _error: *mut NSError| {});
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &done,
        );
    }
    let closed: Arc<dyn Fn() + Send + Sync> = Arc::new(closed);
    let refused = Arc::clone(&closed);
    let added = RcBlock::new(move |error: *mut NSError| {
        guarded((), || {
            if !error.is_null() {
                refused();
            }
        });
    });
    center.addNotificationRequest_withCompletionHandler(&request(id, message, look), Some(&added));
    let checked = RcBlock::new(move |settings: std::ptr::NonNull<UNNotificationSettings>| {
        guarded((), || {
            // SAFETY: The center hands live settings for the duration of the call.
            if unsafe { settings.as_ref() }.authorizationStatus() == UNAuthorizationStatus::Denied {
                closed();
            }
        });
    });
    center.getNotificationSettingsWithCompletionHandler(&checked);
}

/// Whether a notification would reach the user now; never while the self-test runs (R12).
pub fn may_post() -> bool {
    allowed()
}

/// Takes the notification `id` away, whether it shows or waits to.
pub fn remove(id: &str) {
    if !allowed() {
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let ids = NSArray::from_retained_slice(&[ns(id)]);
    center.removeDeliveredNotificationsWithIdentifiers(&ids);
    center.removePendingNotificationRequestsWithIdentifiers(&ids);
}

/// Hands `found` the identifiers of the app's notifications that still show, on any thread; none where posting is
/// not allowed.
pub fn delivered(found: impl Fn(Vec<String>) + Send + Sync + 'static) {
    if !allowed() {
        found(Vec::new());
        return;
    }
    let listed = RcBlock::new(move |notifications: std::ptr::NonNull<NSArray<UNNotification>>| {
        guarded((), || {
            // SAFETY: The center hands a live array for the duration of the call.
            let notifications = unsafe { notifications.as_ref() };
            found(
                notifications
                    .iter()
                    .map(|notification| notification.request().identifier().to_string())
                    .collect(),
            );
        });
    });
    UNUserNotificationCenter::currentNotificationCenter().getDeliveredNotificationsWithCompletionHandler(&listed);
}

/// Registers `categories`, which replace those registered before.
pub fn set_categories(categories: &[Category]) {
    if !allowed() {
        return;
    }
    let none: Retained<NSArray<NSString>> = NSArray::new();
    let registered: Vec<Retained<UNNotificationCategory>> = categories
        .iter()
        .map(|category| {
            let actions: Vec<Retained<UNNotificationAction>> = category
                .buttons
                .iter()
                .enumerate()
                .map(|(index, title)| {
                    UNNotificationAction::actionWithIdentifier_title_options(
                        &ns(&format!("{BUTTON_PREFIX}{}", index + 1)),
                        &ns(title),
                        UNNotificationActionOptions::empty(),
                    )
                })
                .collect();
            let options = if category.reports_dismissal {
                UNNotificationCategoryOptions::CustomDismissAction
            } else {
                UNNotificationCategoryOptions::empty()
            };
            UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
                &ns(&category.id),
                &NSArray::from_retained_slice(&actions),
                &none,
                options,
            )
        })
        .collect();
    UNUserNotificationCenter::currentNotificationCenter()
        .setNotificationCategories(&NSSet::from_retained_slice(&registered));
}

/// What a click on a notification, one of its buttons or its dismissal hands the identifier it was posted under.
type Clicked = Box<dyn Fn(String, Response) + Send + Sync>;

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Clicks` does not implement Drop.
    /// What hears of the user's clicks on the app's notifications and has them show while the app is in front, as the
    /// notification center's delegate.
    #[unsafe(super(NSObject))]
    #[name = "IDENotificationClicks"]
    #[ivars = Clicked]
    pub struct Clicks;

    unsafe impl NSObjectProtocol for Clicks {}

    unsafe impl UNUserNotificationCenterDelegate for Clicks {
        // Without it macOS shows no notification of the app in front.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            let shown = guarded(UNNotificationPresentationOptions::empty(), || {
                UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List
                    | UNNotificationPresentationOptions::Sound
            });
            completion.call((shown,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion: &DynBlock<dyn Fn()>,
        ) {
            guarded((), || {
                let identifier = response.notification().request().identifier().to_string();
                (self.ivars())(identifier, response_of(&response.actionIdentifier().to_string()));
            });
            completion.call(());
        }
    }
);

/// Hands `clicked` the identifier of each notification the user clicks or dismisses and what they did, on whichever
/// thread macOS tells of it, for as long as the app keeps what this returns; none where notifications are not posted.
pub fn follow_clicks(clicked: impl Fn(String, Response) + Send + Sync + 'static) -> Option<Retained<Clicks>> {
    if !allowed() {
        return None;
    }
    let clicked: Clicked = Box::new(clicked);
    let this = Clicks::alloc().set_ivars(clicked);
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let clicks: Retained<Clicks> = unsafe { msg_send![super(this), init] };
    UNUserNotificationCenter::currentNotificationCenter().setDelegate(Some(ProtocolObject::from_ref(&*clicks)));
    Some(clicks)
}

/// What the action `action` macOS reports for a notification was.
fn response_of(action: &str) -> Response {
    // SAFETY: UserNotifications sets its exported identifiers when it loads and never changes them.
    let dismiss = unsafe { UNNotificationDismissActionIdentifier }.to_string();
    if action == dismiss {
        return Response::Dismissed;
    }
    // SAFETY: UserNotifications sets its exported identifiers when it loads and never changes them.
    let default = unsafe { UNNotificationDefaultActionIdentifier }.to_string();
    if action == default {
        return Response::Opened;
    }
    action
        .strip_prefix(BUTTON_PREFIX)
        .and_then(|number| number.parse().ok())
        .map_or(Response::Opened, Response::Button)
}

/// How many notifications were posted, or would have been where posting is not allowed, for the self-test.
pub fn posted() -> usize {
    NOTIFIED.load(Ordering::Relaxed)
}

/// The notification for the tab `id`, shown at once.
fn request(id: &str, message: &Message, look: &Look) -> Retained<UNNotificationRequest> {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&ns(&message.title));
    content.setSubtitle(&ns(&message.subtitle));
    content.setBody(&ns(&message.body));
    if !look.silent {
        content.setSound(Some(&UNNotificationSound::defaultSound()));
    }
    if look.passive {
        content.setInterruptionLevel(UNNotificationInterruptionLevel::Passive);
    }
    if let Some(category) = &look.category {
        content.setCategoryIdentifier(&ns(category));
    }
    UNNotificationRequest::requestWithIdentifier_content_trigger(&ns(id), &content, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(title: &str, subtitle: &str, body: &str) -> Message {
        Message {
            title: title.into(),
            subtitle: subtitle.into(),
            body: body.into(),
        }
    }

    #[test]
    fn a_notification_names_its_workspace_and_tab_and_says_what_happened_at_once() {
        let request = request(
            "agent-7",
            &message("dango", "Fix the parser", "Claude ist fertig."),
            &Look::default(),
        );
        let content = request.content();
        assert_eq!(request.identifier().to_string(), "agent-7");
        assert_eq!(content.title().to_string(), "dango");
        assert_eq!(content.subtitle().to_string(), "Fix the parser");
        assert_eq!(content.body().to_string(), "Claude ist fertig.");
        assert!(content.sound().is_some());
        assert!(request.trigger().is_none(), "shown at once, not scheduled");
    }

    #[test]
    fn a_quiet_notification_has_no_sound_and_keeps_its_category() {
        let look = Look {
            silent: true,
            passive: true,
            category: Some("osc99:1:Ja".into()),
        };
        let content = request("terminal-3:t", &message("dango", "Build", "done"), &look).content();
        assert!(content.sound().is_none());
        assert_eq!(content.interruptionLevel(), UNNotificationInterruptionLevel::Passive);
        assert_eq!(content.categoryIdentifier().to_string(), "osc99:1:Ja");
    }

    #[test]
    fn the_test_run_posts_nothing_counts_it_and_says_it_will_not_show() {
        let before = NOTIFIED.load(Ordering::Relaxed);
        let closed = Arc::new(AtomicBool::new(false));
        let heard = Arc::clone(&closed);
        post_with(
            "agent-8",
            &message("Title", "Tab", "Body"),
            &Look::default(),
            move || {
                heard.store(true, Ordering::SeqCst);
            },
        );
        assert!(!allowed());
        assert!(NOTIFIED.load(Ordering::Relaxed) > before);
        assert!(closed.load(Ordering::SeqCst));
    }

    #[test]
    fn a_button_is_counted_from_one_and_anything_else_opens() {
        assert_eq!(response_of("button-2"), Response::Button(2));
        assert_eq!(response_of("button-x"), Response::Opened);
        assert_eq!(
            response_of("com.apple.UNNotificationDefaultActionIdentifier"),
            Response::Opened
        );
        assert_eq!(
            response_of("com.apple.UNNotificationDismissActionIdentifier"),
            Response::Dismissed
        );
    }
}
