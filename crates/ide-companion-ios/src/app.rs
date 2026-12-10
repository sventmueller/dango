//! The app's start: the application delegate, and the scene delegate that opens the window on the workspace list.

use std::cell::{Cell, OnceCell, RefCell};
use std::time::Duration;

use dispatch2::{DispatchQueue, DispatchTime};
use ide_cloud::Cloud;
use ide_companion::Notice;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSData, NSDictionary, NSError, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIApplicationLaunchOptionsKey, UIBackgroundFetchResult, UIDevice,
    UINavigationController, UIResponder, UIScene, UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIWindow,
    UIWindowScene, UIWindowSceneDelegate,
};
use objc2_user_notifications::{
    UNNotification, UNNotificationPresentationOptions, UNNotificationResponse, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

use crate::look::{guarded, install_texts};
use crate::workspaces::WorkspacesController;
use crate::{link, notify};

pub(crate) struct Delegate {
    cloud: OnceCell<Cloud>,
    /// What a tapped notification is about, when it arrived before the window was there to show it.
    opening: RefCell<Option<Notice>>,
    /// Counts the times the app came to the front or left it, so that only the latest round writes the presence.
    rounds: Cell<u64>,
    reach: crate::reach::Reach,
}

/// How often the app tells the Macs it is still in front.
const PRESENCE: Duration = Duration::from_secs(60);

define_class!(
    // SAFETY: UIResponder has no subclassing requirements and `AppDelegate` does not implement Drop.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionAppDelegate"]
    #[ivars = Delegate]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    impl AppDelegate {
        /// UIKit makes the delegate itself, so the link's slot is set here rather than by a constructor.
        #[unsafe(method_id(init))]
        fn init(this: Allocated<Self>) -> Retained<Self> {
            let this = this.set_ivars(Delegate {
                cloud: OnceCell::new(),
                opening: RefCell::new(None),
                rounds: Cell::new(0),
                reach: crate::reach::Reach::default(),
            });
            // SAFETY: `init` is UIResponder's designated initializer and the ivars are set.
            unsafe { msg_send![super(this), init] }
        }
    }

    unsafe impl UIApplicationDelegate for AppDelegate {
        #[unsafe(method(application:didFinishLaunchingWithOptions:))]
        fn did_finish_launching(
            &self,
            application: &UIApplication,
            _options: Option<&NSDictionary<UIApplicationLaunchOptionsKey, AnyObject>>,
        ) -> bool {
            guarded(true, || {
                let _ = self.ivars().cloud.set(link::open());
                // The sample data neither receives notices nor should a permission alert cover its pictures.
                if !launched_with("-demo") {
                    notify::ask(ProtocolObject::from_ref(self));
                }
                application.registerForRemoteNotifications();
                true
            })
        }

        #[unsafe(method(application:didRegisterForRemoteNotificationsWithDeviceToken:))]
        fn registered(&self, _application: &UIApplication, token: &NSData) {
            eprintln!("companion: push token of {} bytes", token.len());
        }

        #[unsafe(method(application:didFailToRegisterForRemoteNotificationsWithError:))]
        fn not_registered(&self, _application: &UIApplication, error: &NSError) {
            eprintln!("companion: no push token: {}", error.localizedDescription());
        }

        #[unsafe(method(application:didReceiveRemoteNotification:fetchCompletionHandler:))]
        fn pushed(
            &self,
            _application: &UIApplication,
            user_info: &NSDictionary,
            done: &block2::DynBlock<dyn Fn(UIBackgroundFetchResult)>,
        ) {
            guarded((), || {
                if let Some(cloud) = self.ivars().cloud.get() {
                    link::answer(cloud, user_info);
                }
                link::announce();
            });
            done.call((UIBackgroundFetchResult::NewData,));
        }
    }

    unsafe impl UNUserNotificationCenterDelegate for AppDelegate {
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            done: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn tapped(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &block2::DynBlock<dyn Fn()>,
        ) {
            let answered = guarded(false, || {
                let mtm = self.mtm();
                if notify::answer(mtm, response, done.copy()) {
                    return true;
                }
                if let Some(notice) = notify::notice_of(response)
                    && !notify::open(mtm, notice.clone())
                {
                    *self.ivars().opening.borrow_mut() = Some(notice);
                }
                false
            });
            if !answered {
                done.call(());
            }
        }
    }
);

define_class!(
    // SAFETY: UIResponder has no subclassing requirements and `SceneDelegate` does not implement Drop.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionSceneDelegate"]
    #[ivars = OnceCell<Retained<UIWindow>>]
    struct SceneDelegate;

    unsafe impl NSObjectProtocol for SceneDelegate {}

    impl SceneDelegate {
        /// UIKit makes the delegate itself, so the window's slot is set here rather than by a constructor.
        #[unsafe(method_id(init))]
        fn init(this: Allocated<Self>) -> Retained<Self> {
            let this = this.set_ivars(OnceCell::new());
            // SAFETY: `init` is UIResponder's designated initializer and the ivars are set.
            unsafe { msg_send![super(this), init] }
        }
    }

    unsafe impl UISceneDelegate for SceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn will_connect(&self, scene: &UIScene, _session: &UISceneSession, _options: &UISceneConnectionOptions) {
            guarded((), || self.open(scene));
        }

        #[unsafe(method(sceneDidBecomeActive:))]
        fn became_active(&self, _scene: &UIScene) {
            guarded((), || {
                link::announce();
                if !launched_with("-demo") {
                    let round = next_round(self.mtm());
                    present(self.mtm(), round);
                    crate::reach::start(self.mtm(), round, is_current);
                }
            });
        }

        #[unsafe(method(sceneWillResignActive:))]
        fn will_resign_active(&self, _scene: &UIScene) {
            guarded((), || {
                next_round(self.mtm());
            });
        }
    }

    unsafe impl UIWindowSceneDelegate for SceneDelegate {}
);

impl SceneDelegate {
    fn open(&self, scene: &UIScene) {
        let Some(scene) = scene.downcast_ref::<UIWindowScene>() else {
            return;
        };
        let mtm = self.mtm();
        let window = UIWindow::initWithWindowScene(UIWindow::alloc(mtm), scene);
        let list = WorkspacesController::new(mtm, launched_with("-demo"));
        let navigation = UINavigationController::initWithRootViewController(UINavigationController::alloc(mtm), &list);
        navigation.navigationBar().setPrefersLargeTitles(true);
        window.setRootViewController(Some(&navigation));
        window.makeKeyAndVisible();
        let _ = self.ivars().set(window);
        if let Some(path) = opened() {
            list.open(&path);
        }
        if let Some(notice) = take_opening(mtm) {
            notify::open(mtm, notice);
        }
    }
}

/// The app was launched with argument `flag`.
fn launched_with(flag: &str) -> bool {
    std::env::args().any(|a| a == flag)
}

fn with_delegate<T>(mtm: MainThreadMarker, f: impl FnOnce(&AppDelegate) -> Option<T>) -> Option<T> {
    // SAFETY: the delegate is read on the main thread, which `mtm` proves.
    let delegate = unsafe { UIApplication::sharedApplication(mtm).delegate() }?;
    let delegate: &AnyObject = delegate.as_ref();
    f(delegate.downcast_ref::<AppDelegate>()?)
}

/// The container's database, once the app has finished launching.
pub(crate) fn with_cloud(mtm: MainThreadMarker, f: impl FnOnce(&Cloud)) {
    with_delegate(mtm, |d| d.ivars().cloud.get().map(f));
}

/// What is known about the Macs' reachability.
pub(crate) fn with_reach<T>(mtm: MainThreadMarker, f: impl FnOnce(&crate::reach::Reach) -> T) -> Option<T> {
    with_delegate(mtm, |d| Some(f(&d.ivars().reach)))
}

/// Whether round `round` of presence still lasts.
fn is_current(mtm: MainThreadMarker, round: u64) -> bool {
    with_delegate(mtm, |d| Some(d.ivars().rounds.get() == round)).unwrap_or(false)
}

/// Starts a new round of presence, ending the one before; its number.
fn next_round(mtm: MainThreadMarker) -> u64 {
    with_delegate(mtm, |d| {
        let round = d.ivars().rounds.get() + 1;
        d.ivars().rounds.set(round);
        Some(round)
    })
    .unwrap_or_default()
}

/// This iPhone's id for the app's vendor, which names its presence record.
pub(crate) fn device(mtm: MainThreadMarker) -> Option<String> {
    UIDevice::currentDevice(mtm)
        .identifierForVendor()
        .map(|device| device.UUIDString().to_string())
}

/// Tells the Macs the app is in front and again every minute, as long as round `round` lasts.
fn present(mtm: MainThreadMarker, round: u64) {
    if !is_current(mtm, round) {
        return;
    }
    link::refresh_macs();
    if let Some(device) = device(mtm) {
        with_cloud(mtm, |cloud| link::here(cloud, &device));
    }
    let when = DispatchTime::try_from(PRESENCE).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, move || {
        if let Some(mtm) = MainThreadMarker::new() {
            present(mtm, round);
        }
    });
}

/// What a tapped notification is about, still waiting for the window.
fn take_opening(mtm: MainThreadMarker) -> Option<Notice> {
    with_delegate(mtm, |d| d.ivars().opening.borrow_mut().take())
}

/// The screen `-open <workspace>[/<session>]` asks to start on, as `cargo xtask companion --open` passes it.
fn opened() -> Option<String> {
    let arguments: Vec<String> = std::env::args().collect();
    let at = arguments.iter().position(|a| a == "-open")?;
    arguments.get(at + 1).cloned()
}

/// Hands the process to UIKit, which never gives it back.
pub(crate) fn run() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    install_texts();
    // UIKit creates the scene delegate by the name in Info.plist, so its class must be registered before it looks.
    let _ = SceneDelegate::class();
    let delegate = NSString::from_class(AppDelegate::class());
    objc2_ui_kit::UIApplication::main(None, Some(&delegate), mtm);
}
