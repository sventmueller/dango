//! The app's start: the application delegate, and the scene delegate that opens the window on the workspace list.

use std::cell::{Cell, OnceCell, RefCell};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use dispatch2::{DispatchQueue, DispatchTime};
use ide_cloud::Cloud;
use ide_companion::Notice;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_foundation::{NSData, NSDictionary, NSError, NSObjectProtocol, NSSet, NSString, NSURL};
use objc2_ui_kit::{
    UIApplication, UIApplicationDelegate, UIApplicationLaunchOptionsKey, UIApplicationState, UIBackgroundFetchResult,
    UIBlurEffect, UIBlurEffectStyle, UIDevice, UINavigationController, UIOpenURLContext, UIResponder, UIScene,
    UISceneConnectionOptions, UISceneDelegate, UISceneSession, UIView, UIViewAutoresizing, UIVisualEffect,
    UIVisualEffectView, UIWindow, UIWindowScene, UIWindowSceneDelegate,
};
use objc2_user_notifications::{
    UNNotification, UNNotificationPresentationOptions, UNNotificationResponse, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

use crate::appearance::{guarded, install_texts};
use crate::link::PushWait;
use crate::watched_threads::{Presence, Watching};
use crate::workspaces::WorkspacesController;
use crate::{link, notify};

pub(crate) struct Delegate {
    cloud: OnceCell<Cloud>,
    /// What a tapped notification is about, when it arrived before the window was there to show it.
    opening: RefCell<Option<Notice>>,
    /// Counts the times the app came to the front or left it, so that only the latest round writes the presence.
    rounds: Cell<u64>,
    reach: crate::mac_reach::Reach,
    /// The background push being handled, whose reads [`push_hold`] joins while its notifications are posted.
    push: RefCell<Option<Arc<PushWait>>>,
    abilities: RefCell<ide_companion::Abilities>,
    watching: RefCell<Watching>,
    outbox: crate::outbox::send::Store,
}

/// How long a background push may wait for its reads; iOS ends the app after about 30 seconds.
const PUSH_PATIENCE: Duration = Duration::from_secs(25);
/// How old a temporary file left by an earlier run must be before the launch removes it.
const STALE: Duration = Duration::from_secs(24 * 60 * 60);
/// The temporary files the app writes: CloudKit's asset copies, a prompt's pictures and previews.
const TEMPORARY: [&str; 3] = ["ckasset-", "prompt-", "preview-"];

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
                reach: crate::mac_reach::Reach::default(),
                push: RefCell::new(None),
                abilities: RefCell::default(),
                watching: RefCell::default(),
                outbox: crate::outbox::send::Store::default(),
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
                sweep_temporary();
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
            let wait = Arc::new(PushWait::new(self.mtm(), done.copy()));
            *self.ivars().push.borrow_mut() = Some(Arc::clone(&wait));
            guarded((), || {
                if let Some(cloud) = self.ivars().cloud.get() {
                    link::answer(cloud, user_info);
                }
                link::pushed(user_info);
            });
            self.ivars().push.borrow_mut().take();
            let late = Arc::downgrade(&wait);
            drop(wait);
            crate::remote::after(self.mtm(), PUSH_PATIENCE, move |_| {
                if let Some(wait) = late.upgrade() {
                    wait.finish(UIBackgroundFetchResult::NewData);
                }
            });
        }

        #[unsafe(method(applicationProtectedDataWillBecomeUnavailable:))]
        fn locking(&self, _application: &UIApplication) {
            guarded((), || crate::voice::locked(self.mtm()));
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
    #[ivars = Scene]
    struct SceneDelegate;

    unsafe impl NSObjectProtocol for SceneDelegate {}

    impl SceneDelegate {
        /// UIKit makes the delegate itself, so the window's slot is set here rather than by a constructor.
        #[unsafe(method_id(init))]
        fn init(this: Allocated<Self>) -> Retained<Self> {
            let this = this.set_ivars(Scene::default());
            // SAFETY: `init` is UIResponder's designated initializer and the ivars are set.
            unsafe { msg_send![super(this), init] }
        }
    }

    unsafe impl UISceneDelegate for SceneDelegate {
        #[unsafe(method(scene:willConnectToSession:options:))]
        fn will_connect(&self, scene: &UIScene, _session: &UISceneSession, options: &UISceneConnectionOptions) {
            guarded((), || {
                self.open(scene);
                // UIKit returns nil here when the app was not opened by a link, which the generated binding rejects.
                // SAFETY: `URLContexts` takes no arguments and returns an optional set of contexts.
                let contexts: Option<Retained<NSSet<UIOpenURLContext>>> = unsafe { msg_send![options, URLContexts] };
                if let Some(contexts) = contexts {
                    self.follow(&contexts);
                }
            });
        }

        #[unsafe(method(scene:openURLContexts:))]
        fn open_urls(&self, _scene: &UIScene, contexts: &NSSet<UIOpenURLContext>) {
            guarded((), || self.follow(contexts));
        }

        #[unsafe(method(sceneDidBecomeActive:))]
        fn became_active(&self, _scene: &UIScene) {
            guarded((), || {
                self.uncover();
                crate::direct::pool::set_front(true);
                link::announce();
                link::became_active();
                if !launched_with("-demo") {
                    let round = next_round(self.mtm());
                    with_delegate(self.mtm(), |d| {
                        d.ivars().watching.borrow_mut().front();
                        Some(())
                    });
                    present(self.mtm(), round);
                    crate::mac_reach::start(self.mtm(), round, is_current);
                    crate::outbox::deliver::foreground(self.mtm());
                    crate::sent_images::sweep_soon();
                }
            });
        }

        #[unsafe(method(sceneWillResignActive:))]
        fn will_resign_active(&self, _scene: &UIScene) {
            guarded((), || {
                next_round(self.mtm());
                self.cover();
            });
        }

        #[unsafe(method(sceneDidEnterBackground:))]
        fn entered_background(&self, _scene: &UIScene) {
            guarded((), || {
                self.cover();
                crate::direct::pool::set_front(false);
                crate::voice::backgrounded(self.mtm());
            });
        }
    }

    unsafe impl UIWindowSceneDelegate for SceneDelegate {}
);

/// The scene's window and the blur that hides it in the app switcher.
#[derive(Default)]
pub(crate) struct Scene {
    window: OnceCell<Retained<UIWindow>>,
    cover: RefCell<Option<Retained<UIVisualEffectView>>>,
}

impl SceneDelegate {
    /// Blurs the window, so the app switcher's picture of it shows no code or messages.
    fn cover(&self) {
        let Some(window) = self.ivars().window.get() else {
            return;
        };
        if self.ivars().cover.borrow().is_some() {
            return;
        }
        let mtm = self.mtm();
        let blur = UIBlurEffect::effectWithStyle(UIBlurEffectStyle::SystemMaterial, mtm);
        let effect: &UIVisualEffect = &blur;
        let cover = UIVisualEffectView::initWithEffect(UIVisualEffectView::alloc(mtm), Some(effect));
        cover.setFrame(window.bounds());
        cover.setAutoresizingMask(UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight);
        let view: &UIView = &cover;
        window.addSubview(view);
        *self.ivars().cover.borrow_mut() = Some(cover);
    }

    fn uncover(&self) {
        if let Some(cover) = self.ivars().cover.borrow_mut().take() {
            cover.removeFromSuperview();
        }
    }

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
        let _ = self.ivars().window.set(window);
        if let Some(path) = opened() {
            list.open(&path);
        }
        if let Some(notice) = take_opening(mtm) {
            notify::open(mtm, notice);
        }
    }
}

impl SceneDelegate {
    /// Shows what a link of the widget names, `<bundle id>://open/<workspace>[/<session>]`, over the first screen.
    fn follow(&self, contexts: &NSSet<UIOpenURLContext>) {
        let Some(path) = contexts.iter().find_map(|context| widget_path(&context.URL())) else {
            return;
        };
        let Some(navigation) = (self.ivars().window.get())
            .and_then(|window| window.rootViewController())
            .and_then(|root| root.downcast::<UINavigationController>().ok())
        else {
            return;
        };
        navigation.popToRootViewControllerAnimated(false);
        let root = navigation.viewControllers().firstObject();
        if let Some(list) = root
            .as_deref()
            .and_then(|root| root.downcast_ref::<WorkspacesController>())
        {
            list.open(&path);
        }
    }
}

/// The `<workspace>[/<session>]` a widget's link opens.
fn widget_path(url: &NSURL) -> Option<String> {
    if url.scheme()?.to_string() != ide_product::COMPANION_BUNDLE_ID || url.host()?.to_string() != "open" {
        return None;
    }
    let path = url.path()?.to_string();
    Some(path.trim_start_matches('/').to_owned()).filter(|path| !path.is_empty())
}

/// The app was launched with argument `flag`.
pub(crate) fn launched_with(flag: &str) -> bool {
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
pub(crate) fn with_reach<T>(mtm: MainThreadMarker, f: impl FnOnce(&crate::mac_reach::Reach) -> T) -> Option<T> {
    with_delegate(mtm, |d| Some(f(&d.ivars().reach)))
}

/// The outbox and its deliverer.
pub(crate) fn with_outbox<T>(mtm: MainThreadMarker, f: impl FnOnce(&crate::outbox::send::Store) -> T) -> Option<T> {
    with_delegate(mtm, |d| Some(f(&d.ivars().outbox)))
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

/// The background push being handled, which the read or write about to start keeps from reporting done; `None`
/// outside a push.
pub(crate) fn push_hold() -> Option<Arc<PushWait>> {
    let mtm = MainThreadMarker::new()?;
    with_delegate(mtm, |d| d.ivars().push.borrow().clone()).inspect(|wait| wait.joined())
}

/// Removes the temporary files of earlier runs that are older than [`STALE`], off the main thread.
fn sweep_temporary() {
    let started = std::thread::Builder::new()
        .name("companion-sweep".to_owned())
        .spawn(|| {
            let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
                return;
            };
            let now = SystemTime::now();
            // A copy keeps its source's time, so this run's own files are told apart by the process id in their name.
            let this_run = format!("-{}", std::process::id());
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let mine = name.contains(&format!("{this_run}-")) || name.ends_with(&this_run);
                let ours = !mine && TEMPORARY.iter().any(|prefix| name.starts_with(prefix));
                let Ok(meta) = entry.metadata() else { continue };
                let old = meta
                    .modified()
                    .ok()
                    .and_then(|at| now.duration_since(at).ok())
                    .is_some_and(|age| age >= STALE);
                if !(ours && old) {
                    continue;
                }
                let path = entry.path();
                let _ = if meta.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                };
            }
        });
    if let Err(why) = started {
        eprintln!("companion: temporary files not swept: {why}");
    }
}

/// Notes what the active Macs can.
pub(crate) fn set_abilities(mtm: MainThreadMarker, abilities: ide_companion::Abilities) {
    with_delegate(mtm, |d| {
        *d.ivars().abilities.borrow_mut() = abilities;
        Some(())
    });
}

/// Notes that the thread of session `session` came on screen, or left it when not `on`, and tells the Macs at once
/// when that changes the sessions watched.
pub(crate) fn shown(mtm: MainThreadMarker, session: &str, on: bool) {
    with_delegate(mtm, |d| {
        d.ivars().watching.borrow_mut().shown(session, on);
        Some(())
    });
    let active = UIApplication::sharedApplication(mtm).applicationState() == UIApplicationState::Active;
    if active && !launched_with("-demo") {
        write_presence(mtm, Watching::changed);
    }
}

/// Who sends a command from this iPhone: its presence record and what the Macs read.
pub(crate) fn sender(mtm: MainThreadMarker) -> link::Sender {
    link::Sender {
        device: device(mtm),
        abilities: with_delegate(mtm, |d| Some(d.ivars().abilities.borrow().clone())).unwrap_or_default(),
    }
}

/// This iPhone's id for the app's vendor, which names its presence record.
pub(crate) fn device(mtm: MainThreadMarker) -> Option<String> {
    UIDevice::currentDevice(mtm)
        .identifierForVendor()
        .map(|device| device.UUIDString().to_string())
}

/// Tells the Macs the app is in front, again every minute and every ten seconds while it shows a thread, as long as
/// round `round` lasts.
fn present(mtm: MainThreadMarker, round: u64) {
    if !is_current(mtm, round) {
        return;
    }
    write_presence(mtm, Watching::tick);
    let every = Duration::from_secs_f64(ide_companion::WATCH_EVERY_MS / 1000.0);
    let when = DispatchTime::try_from(every).unwrap_or(DispatchTime::NOW);
    let _ = DispatchQueue::main().after(when, move || {
        if let Some(mtm) = MainThreadMarker::new() {
            present(mtm, round);
        }
    });
}

/// Writes the presence record if `due` says what it is to say at the time given, as Macs that take `Watch` or not.
fn write_presence(mtm: MainThreadMarker, due: fn(&mut Watching, f64, bool) -> Option<Presence>) {
    let from = sender(mtm);
    let Some(device) = from.device.clone() else { return };
    let watch = from.abilities.watch();
    let Some(presence) = with_delegate(mtm, |d| due(&mut d.ivars().watching.borrow_mut(), link::now(), watch)) else {
        return;
    };
    with_cloud(mtm, |cloud| match presence {
        Presence::Here => link::here(cloud, &device),
        Presence::Watch(sessions) => link::watch(cloud, from, sessions),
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
