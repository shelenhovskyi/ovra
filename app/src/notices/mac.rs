//! macOS: the User Notifications framework. It needs the app's bundle (a
//! build run straight from `target/`, as `tauri dev` does, has none), so
//! without one every call says `unsupported` and the window uses the page's
//! `Notification` instead.
#![allow(unsafe_code)]

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSError, NSSet, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
    UNNotificationAction, UNNotificationActionOptions, UNNotificationCategory,
    UNNotificationCategoryOptions, UNNotificationPresentationOptions, UNNotificationRequest,
    UNNotificationResponse, UNNotificationSettings, UNNotificationSound, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};
use tauri::{AppHandle, Runtime};
use tokio::sync::oneshot;

use super::{ALLOW_ID, DENY_ID, Notice, NoticeCall, Pressed};

/// The category of a notification about one request: it carries the two buttons.
const ASK_CATEGORY: &str = "ovra.ask";

/// Who hears a press: set once, at launch.
static PRESSED: OnceLock<Box<dyn Fn(Pressed) + Send + Sync>> = OnceLock::new();
/// The system identifier each tag is shown under now, so a newer one takes its place.
static SHOWN: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn shown() -> std::sync::MutexGuard<'static, HashMap<String, String>> {
    SHOWN
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// The notification center, or `None` outside an app bundle, where asking
/// for it would end the process.
fn center() -> Option<Retained<UNUserNotificationCenter>> {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier()?;
    if !bundle.bundlePath().to_string().ends_with(".app") {
        return None;
    }
    Some(UNUserNotificationCenter::currentNotificationCenter())
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Delegate` does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "OvraNoticeDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        // Shown even while Ovra is in front: the window only sends one while it is not.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            handler.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            handler: &block2::DynBlock<dyn Fn()>,
        ) {
            let identifier = response.notification().request().identifier().to_string();
            let action = response.actionIdentifier().to_string();
            if let (Some(pressed), Some(hear)) =
                (super::pressed(&identifier, &action), PRESSED.get())
            {
                hear(pressed);
            }
            handler.call(());
        }
    }
);

impl Delegate {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(());
        // SAFETY: NSObject's `init` on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

/// Registers the buttons and who hears presses; takes back what an earlier
/// run left in Notification Center, since its requests are gone.
pub(super) fn setup<R: Runtime>(app: AppHandle<R>) {
    let Some(center) = center() else {
        return;
    };
    let _ = PRESSED.set(Box::new(move |pressed| super::hand_over(&app, &pressed)));
    let delegate = Delegate::new();
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The center holds its delegate weakly: this one lives as long as the app.
    std::mem::forget(delegate);

    let allow = UNNotificationAction::actionWithIdentifier_title_options(
        &NSString::from_str(ALLOW_ID),
        &NSString::from_str("Allow once"),
        // Not from a locked screen.
        UNNotificationActionOptions::AuthenticationRequired,
    );
    let deny = UNNotificationAction::actionWithIdentifier_title_options(
        &NSString::from_str(DENY_ID),
        &NSString::from_str("Deny"),
        UNNotificationActionOptions::Destructive,
    );
    let category = UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
        &NSString::from_str(ASK_CATEGORY),
        &NSArray::from_retained_slice(&[allow, deny]),
        &NSArray::new(),
        UNNotificationCategoryOptions::empty(),
    );
    center.setNotificationCategories(&NSSet::from_retained_slice(&[category]));
    center.removeAllDeliveredNotifications();
}

// The framework's objects never cross an `await`: each step starts the call
// and hands back what will carry its answer.
pub(super) async fn run(call: NoticeCall) -> Result<Option<&'static str>, String> {
    match call {
        NoticeCall::Permission => Ok(Some(match status() {
            Some(got) => word(got.await.ok()),
            None => "unsupported",
        })),
        NoticeCall::Request => {
            let Some(got) = request() else {
                return Ok(Some("unsupported"));
            };
            let _ = got.await;
            // Read back: an answer given before says the same as a new one.
            Ok(Some(match status() {
                Some(got) => word(got.await.ok()),
                None => "unsupported",
            }))
        }
        NoticeCall::Show(notice) => {
            let notice = notice
                .checked()
                .ok_or_else(|| "Ovra could not show that notification.".to_owned())?;
            let Some(got) = show(&notice) else {
                return Ok(None);
            };
            match got.await {
                Ok(Some(said)) => Err(format!("macOS did not show the notification: {said}")),
                _ => Ok(None),
            }
        }
        NoticeCall::Settings => {
            // Asked first: an app that never asked has no page there to open.
            if let Some(got) = request() {
                let _ = got.await;
            }
            let id = NSBundle::mainBundle()
                .bundleIdentifier()
                .map_or_else(|| "dev.ovra.app".to_owned(), |id| id.to_string());
            std::process::Command::new("/usr/bin/open")
                .arg(format!(
                    "x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={id}"
                ))
                .status()
                .map_err(|err| format!("Ovra could not open the system's settings: {err}"))?;
            Ok(None)
        }
        NoticeCall::Close { tag } => {
            let identifier = shown().remove(&tag);
            if let (Some(identifier), Some(center)) = (identifier, center()) {
                take_back(&center, &identifier);
            }
            Ok(None)
        }
    }
}

fn word(status: Option<UNAuthorizationStatus>) -> &'static str {
    match status {
        Some(UNAuthorizationStatus::NotDetermined) => "default",
        Some(UNAuthorizationStatus::Denied) => "denied",
        Some(_) => "granted",
        None => "unsupported",
    }
}

/// Sends `value` once from a block the framework may call from any thread.
fn once<T>(send: oneshot::Sender<T>) -> impl Fn(T) {
    let send = Mutex::new(Some(send));
    move |value| {
        if let Some(send) = send.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = send.send(value);
        }
    }
}

fn status() -> Option<oneshot::Receiver<UNAuthorizationStatus>> {
    let center = center()?;
    let (send, got) = oneshot::channel();
    let send = once(send);
    let done = RcBlock::new(move |settings: std::ptr::NonNull<UNNotificationSettings>| {
        // SAFETY: the framework hands a valid settings object for the call.
        send(unsafe { settings.as_ref() }.authorizationStatus());
    });
    center.getNotificationSettingsWithCompletionHandler(&done);
    Some(got)
}

/// Asks the person; the system shows its question only the first time.
fn request() -> Option<oneshot::Receiver<()>> {
    let center = center()?;
    let (send, got) = oneshot::channel();
    let send = once(send);
    let done = RcBlock::new(move |_granted: Bool, _error: *mut NSError| send(()));
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
        &done,
    );
    Some(got)
}

/// Shows `notice` in place of its tag's older one; the answer carries what macOS said if it refused.
fn show(notice: &Notice) -> Option<oneshot::Receiver<Option<String>>> {
    let center = center()?;
    let identifier = notice.identifier();
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&notice.title));
    content.setBody(&NSString::from_str(&notice.body));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    if let Some(thread) = &notice.thread {
        content.setThreadIdentifier(&NSString::from_str(thread));
    }
    if notice.ask.is_some() {
        content.setCategoryIdentifier(&NSString::from_str(ASK_CATEGORY));
    }
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&identifier),
        &content,
        None,
    );
    // The same identifier replaces itself; another one would stay beside it.
    let old = shown().insert(notice.tag.clone(), identifier.clone());
    if let Some(old) = old
        && old != identifier
    {
        take_back(&center, &old);
    }
    let (send, got) = oneshot::channel();
    let send = once(send);
    let done = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: the framework hands a valid error or null.
        send(unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string()));
    });
    center.addNotificationRequest_withCompletionHandler(&request, Some(&done));
    Some(got)
}

fn take_back(center: &UNUserNotificationCenter, identifier: &str) {
    let ids = NSArray::from_retained_slice(&[NSString::from_str(identifier)]);
    center.removeDeliveredNotificationsWithIdentifiers(&ids);
    center.removePendingNotificationRequestsWithIdentifiers(&ids);
}
