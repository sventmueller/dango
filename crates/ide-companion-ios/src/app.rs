//! The app's start: the application delegate, and the scene delegate that opens the window on the workspace list.

use std::cell::OnceCell;

use ide_cloud::Cloud;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSData, NSDictionary, NSError, NSObjectProtocol, NSString};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIApplicationLaunchOptionsKey, UIBackgroundFetchResult,
    UINavigationController, UIResponder, UIScene, UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIWindow,
    UIWindowScene, UIWindowSceneDelegate,
};

use crate::link;
use crate::look::{guarded, install_texts};
use crate::workspaces::WorkspacesController;

define_class!(
    // SAFETY: UIResponder has no subclassing requirements and `AppDelegate` does not implement Drop.
    #[unsafe(super(UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECompanionAppDelegate"]
    #[ivars = OnceCell<Cloud>]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    impl AppDelegate {
        /// UIKit makes the delegate itself, so the link's slot is set here rather than by a constructor.
        #[unsafe(method_id(init))]
        fn init(this: Allocated<Self>) -> Retained<Self> {
            let this = this.set_ivars(OnceCell::new());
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
                let _ = self.ivars().set(link::open());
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
                if let Some(cloud) = self.ivars().get() {
                    link::answer(cloud, user_info);
                }
                link::announce();
            });
            done.call((UIBackgroundFetchResult::NewData,));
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
            guarded((), link::announce);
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
        if let Some(path) = opened() {
            list.open(&path);
        }
        let _ = self.ivars().set(window);
    }
}

/// The app was launched with argument `flag`.
fn launched_with(flag: &str) -> bool {
    std::env::args().any(|a| a == flag)
}

/// The container's database, once the app has finished launching.
pub(crate) fn with_cloud(mtm: MainThreadMarker, f: impl FnOnce(&Cloud)) {
    // SAFETY: the delegate is read on the main thread, which `mtm` proves.
    let Some(delegate) = (unsafe { UIApplication::sharedApplication(mtm).delegate() }) else {
        return;
    };
    let delegate: &AnyObject = delegate.as_ref();
    if let Some(cloud) = delegate.downcast_ref::<AppDelegate>().and_then(|d| d.ivars().get()) {
        f(cloud);
    }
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
