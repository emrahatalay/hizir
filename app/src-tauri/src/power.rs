//! Keeps macOS App Nap from throttling timers and sockets while downloads run, and lets the
//! system nap the app again once it is idle. Other platforms need nothing here.

use tauri::AppHandle;

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;

    use objc2::{rc::Retained, runtime::ProtocolObject};
    use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, NSString};

    thread_local! {
        // The activity token is not `Send`, so it lives on the main thread only.
        static ACTIVITY: RefCell<Option<Retained<ProtocolObject<dyn NSObjectProtocol>>>> =
            const { RefCell::new(None) };
    }

    pub fn set(busy: bool) {
        ACTIVITY.with_borrow_mut(|activity| {
            let info = NSProcessInfo::processInfo();
            if busy && activity.is_none() {
                let reason = NSString::from_str("Downloading files");
                *activity = Some(info.beginActivityWithOptions_reason(
                    NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
                    &reason,
                ));
            } else if !busy && let Some(token) = activity.take() {
                // SAFETY: `token` is exactly the object `beginActivityWithOptions:reason:`
                // returned and is ended once, which is the documented contract.
                #[allow(unsafe_code)]
                unsafe {
                    info.endActivity(&token);
                }
            }
        });
    }
}

pub fn set_busy(app: &AppHandle, busy: bool) {
    #[cfg(target_os = "macos")]
    {
        let _ = app.run_on_main_thread(move || mac::set(busy));
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, busy);
    }
}
