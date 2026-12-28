//! Sends all the pages of an agent on another machine ask for through its [`Gate`], and takes WebRTC from them, whose
//! connections ask no proxy.

use std::ffi::{CStr, CString, c_char};
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, msg_send};
use objc2_foundation::{NSArray, NSData, NSDataBase64EncodingOptions, NSNumber, NSUUID};
use objc2_web_kit::WKWebViewConfiguration;

use super::gate::Gate;
use super::view::AgentView;
use ide_ui_common::util::{guarded, ns};

const DOING: &str = "leading an agent's pages past this Mac";
const USER: &CStr = c"agent";

// objc2-web-kit leaves these out, as no crate it knows binds Network.
#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    fn nw_endpoint_create_host(host: *const c_char, port: *const c_char) -> *mut AnyObject;
    fn nw_proxy_config_create_http_connect(endpoint: *mut AnyObject, tls: *mut AnyObject) -> *mut AnyObject;
    fn nw_proxy_config_set_username_and_password(proxy: *mut AnyObject, user: *const c_char, password: *const c_char);
    fn nw_proxy_config_set_failover_allowed(proxy: *mut AnyObject, allowed: bool);
}

/// Has the pages of `view`, which is made with `config`, reach the network only through the gate of its agent, which
/// its other tabs share; without one its shield never holds.
pub(super) fn lead(view: &AgentView, config: &WKWebViewConfiguration) {
    let ivars = view.ivars();
    if ivars.who.machine.is_none() || !without_calls(config) {
        return;
    }
    let others = view.agents().all_of(view.who());
    let shared = (others.iter()).find_map(|other| other.ivars().shield.gate.get().cloned());
    let Some(gate) = shared.or_else(|| through_a_new_gate(config)) else {
        return;
    };
    // The view is new, so it has none yet.
    drop(ivars.shield.gate.set(gate));
}

fn through_a_new_gate(config: &WKWebViewConfiguration) -> Option<Rc<Gate>> {
    let password = NSUUID::UUID().UUIDString().to_string();
    let user = USER.to_string_lossy();
    let pass = NSData::with_bytes(format!("{user}:{password}").as_bytes())
        .base64EncodedStringWithOptions(NSDataBase64EncodingOptions::empty());
    let gate = Gate::open(format!("Basic {pass}"))
        .inspect_err(|why| ide_core::diag::report(DOING, why))
        .ok()?;
    let proxy = proxy(gate.port(), &CString::new(password).ok()?)?;
    let is_set = guarded(false, || {
        // SAFETY: The store takes an array of proxies from macOS 14 on, the app's minimum, before any page loads.
        unsafe {
            let store = config.websiteDataStore();
            let _: () = msg_send![&*store, setProxyConfigurations: &*NSArray::from_retained_slice(&[proxy])];
        }
        true
    });
    is_set.then(|| Rc::new(gate))
}

fn proxy(port: u16, password: &CStr) -> Option<Retained<AnyObject>> {
    let port = CString::new(port.to_string()).ok()?;
    // SAFETY: The strings end in a nul and are copied; what the two functions create is an Objective-C object the
    // caller owns, or nil.
    unsafe {
        let endpoint = Retained::from_raw(nw_endpoint_create_host(c"127.0.0.1".as_ptr(), port.as_ptr()))?;
        let proxy = nw_proxy_config_create_http_connect(Retained::as_ptr(&endpoint).cast_mut(), std::ptr::null_mut());
        let proxy = Retained::from_raw(proxy)?;
        let at = Retained::as_ptr(&proxy).cast_mut();
        nw_proxy_config_set_username_and_password(at, USER.as_ptr(), password.as_ptr());
        // Otherwise a page the gate refuses would load past it.
        nw_proxy_config_set_failover_allowed(at, false);
        Some(proxy)
    }
}

/// Turns WebRTC off for views made with `config`, frames included; whether WebKit took it.
fn without_calls(config: &WKWebViewConfiguration) -> bool {
    guarded(false, || {
        // SAFETY: The preferences answer this key with a BOOL property, which WebKit offers through key-value coding
        // only; an unknown key raises an exception, which objc2 turns into a panic that `guarded` stops.
        unsafe {
            let off = NSNumber::new_bool(false);
            let _: () = msg_send![&*config.preferences(), setValue: &*off, forKey: &*ns("peerConnectionEnabled")];
        }
        true
    })
}
