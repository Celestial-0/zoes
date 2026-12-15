//! Navigation policy doesn't see images, fetch or WebSocket requests. Install the loopback
//! restrictions in WebKit before it gets the document that can issue those requests.
use crate::Event;
use crate::forward::Routes;
use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_foundation::{NSError, NSString};
use objc2_web_kit::{WKContentRuleList, WKContentRuleListStore};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use wry::{WebView, WebViewExtMacOS};

pub(crate) fn load(view: &Rc<WebView>, routes: &Rc<RefCell<Routes>>, url: String, sink: Rc<dyn Fn(Event)>) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mtm = MainThreadMarker::new().expect("WebKit runs on the main thread");
    // SAFETY: all WebKit calls, including the completion handlers, run on the main thread.
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(mtm) }) else { return sink(Event::FilterFailed) };
    let id = NSString::from_str(&format!("zoes-preview-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let (rules, revoked) = routes.borrow().rules();
    let rules = NSString::from_str(&rules);
    let navigation = routes.borrow().navigation;
    let (view, routes) = (Rc::downgrade(view), Rc::downgrade(routes));
    let (compiled, key) = (store.clone(), id.clone());
    let done = RcBlock::new(move |list: *mut WKContentRuleList, _: *mut NSError| {
        let current = view.upgrade();
        // SAFETY: WebKit keeps the list alive for this callback. The controller retains it
        // independently of the compiled copy on disk.
        unsafe {
            compiled.removeContentRuleListForIdentifier_completionHandler(Some(&key), Some(&RcBlock::new(|_: *mut NSError| {})));
            let (Some(view), Some(routes)) = (current, routes.upgrade()) else { return };
            if routes.borrow().navigation != navigation {
                return;
            }
            let Some(list) = list.as_ref() else { return sink(Event::FilterFailed) };
            view.manager().removeAllContentRuleLists();
            view.manager().addContentRuleList(list);
            routes.borrow_mut().release(&revoked);
            if routes.borrow().allows(&url) {
                let _ = view.load_url(&url);
            }
        }
    });
    // SAFETY: non-null strings and block. WebKit copies the block for asynchronous completion.
    unsafe { store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(Some(&id), Some(&rules), Some(&done)) };
}
