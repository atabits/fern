//! macOS menu bar (`NSStatusBar` / `NSStatusItem`) backend.

use std::cell::RefCell;

use dispatch2::DispatchQueue;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender};
use gpui::Window;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{AnyThread as _, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDidBecomeActiveNotification, NSApplicationTerminateReply,
    NSControlStateValueOff, NSControlStateValueOn,
    NSImage, NSMenu, NSMenuItem, NSStatusBar,
    NSStatusItem, NSVariableStatusItemLength, NSWindow, NSWindowButton,
    NSWindowDidMiniaturizeNotification,
};
use objc2_foundation::{
    NSData, NSInteger, NSNotification, NSNotificationCenter, NSObject, NSObjectProtocol, NSSize,
    NSString,
};

use super::{TrayAction, TrayLabels, TrayPrefs};

const TAG_ACTIVATE: NSInteger = 1000;
const TAG_START_POMO: NSInteger = 1001;
const TAG_START_STOPWATCH: NSInteger = 1002;
const TAG_ALWAYS_ON_TOP: NSInteger = 1003;
const TAG_QUIT: NSInteger = 1004;

static TRAY_ICON_PNG: &[u8] = include_bytes!("../../../../assets/icon/tray-monochrome-dark.png");

fn apply_status_icon(status_item: &NSStatusItem, mtm: MainThreadMarker) {
    let Some(button) = status_item.button(mtm) else {
        return;
    };
    let data = NSData::with_bytes(TRAY_ICON_PNG);
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        image.setSize(NSSize::new(18.0, 18.0));
        // Template images automatically adapt to macOS dark/light menu bars and vibrancy.
        image.setTemplate(true);
        button.setImage(Some(&image));
    } else {
        button.setTitle(&NSString::from_str("Fern"));
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing invariants; FernTrayTarget has no custom Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct FernTrayTarget;

    unsafe impl NSObjectProtocol for FernTrayTarget {}

    impl FernTrayTarget {
        #[unsafe(method(onTrayMenuItem:))]
        fn on_tray_menu_item(&self, sender: Option<&NSMenuItem>) {
            let Some(item) = sender else { return };
            let action = match item.tag() {
                TAG_ACTIVATE => Some(TrayAction::Activate),
                TAG_START_POMO => Some(TrayAction::StartPomo),
                TAG_START_STOPWATCH => Some(TrayAction::StartStopwatch),
                TAG_ALWAYS_ON_TOP => Some(TrayAction::ToggleAlwaysOnTop),
                TAG_QUIT => Some(TrayAction::Quit),
                _ => None,
            };
            if let Some(action) = action {
                SENDER.with(|slot| {
                    if let Ok(borrow) = slot.try_borrow()
                        && let Some(tx) = borrow.as_ref()
                    {
                        let _ = tx.unbounded_send(action);
                    }
                });
            }
        }

        #[unsafe(method(onMinimizeButton:))]
        fn on_minimize_button(&self, _: Option<&AnyObject>) {
            let action = STATE.with(|slot| {
                let Ok(borrow) = slot.try_borrow() else { return None };
                let state = borrow.as_ref()?;
                Some((state.window.clone()?, state.enabled && !state.quitting))
            });
            if let Some((window, hide_to_tray)) = action {
                if hide_to_tray {
                    window.orderOut(None);
                } else {
                    window.performMiniaturize(None);
                }
            }
        }

        #[unsafe(method(onAppDidBecomeActive:))]
        fn on_app_did_become_active(&self, _: Option<&NSNotification>) {
            // Badge permission may have changed in System Settings while Fern was inactive.
            refresh_dock_badge();
        }

        #[unsafe(method(onWindowDidMiniaturize:))]
        fn on_window_did_miniaturize(&self, _: Option<&NSNotification>) {
            let should_defer = STATE.with(|slot| {
                let Ok(mut borrow) = slot.try_borrow_mut() else { return false };
                let Some(state) = borrow.as_mut() else { return false };
                if !state.enabled || state.quitting || state.hiding_from_minimize {
                    return false;
                }
                state.hiding_from_minimize = true;
                true
            });
            if should_defer {
                // Defer to the next main-queue turn so we never mutate window state
                // re-entrantly inside AppKit's notification delivery stack.
                DispatchQueue::main().exec_async(|| {
                    let window = STATE.with(|slot| {
                        let Ok(mut borrow) = slot.try_borrow_mut() else { return None };
                        let state = borrow.as_mut()?;
                        if !state.hiding_from_minimize {
                            return None;
                        }
                        if !state.enabled || state.quitting {
                            state.hiding_from_minimize = false;
                            return None;
                        }
                        state.window.clone()
                    });
                    if let Some(window) = window {
                        if window.isMiniaturized() {
                            // Deminiaturize first so AppKit removes the Dock mini-tile
                            // instead of leaving an orphaned Dock entry after `orderOut`.
                            window.deminiaturize(None);
                        }
                        window.orderOut(None);
                        STATE.with(|slot| {
                            if let Ok(mut borrow) = slot.try_borrow_mut()
                                && let Some(state) = borrow.as_mut()
                            {
                                state.hiding_from_minimize = false;
                            }
                        });
                    }
                });
            }
        }
    }
);

struct MinimizeButtonBinding {
    target: Option<Retained<AnyObject>>,
    action: Option<Sel>,
}

struct State {
    window: Option<Retained<NSWindow>>,
    orig_minimize_binding: Option<MinimizeButtonBinding>,
    status_item: Retained<NSStatusItem>,
    // Declared before `target` so `NSMenu` (whose items weakly target `FernTrayTarget`)
    // always drops before `target` is released.
    menu: Retained<NSMenu>,
    target: Retained<FernTrayTarget>,
    enabled: bool,
    always_on_top: bool,
    hide_dock_icon: bool,
    quitting: bool,
    hiding_from_minimize: bool,
    labels: TrayLabels,
    last_tip: String,
    focus_title: String,
    badge_count: Option<usize>,
}

fn apply_dock_badge(label: Option<String>, mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    let dock_tile = app.dockTile();
    let label = label.as_deref().map(NSString::from_str);
    // AppKit can still cache the label it tried to send before the Dock was ready.
    if label.is_some() && dock_tile.badgeLabel() == label {
        dock_tile.setBadgeLabel(None);
    }
    dock_tile.setBadgeLabel(label.as_deref());
    dock_tile.display();
}

/// Authorization callbacks can arrive off the main thread. Read the latest state on the
/// next main-queue turn, after any activation policy change, even if the count is unchanged.
pub(crate) fn refresh_dock_badge() {
    DispatchQueue::main().exec_async(|| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        let label = STATE.with_borrow(|slot| {
            let state = slot.as_ref()?;
            super::format_dock_badge(state.badge_count, state.hide_dock_icon)
        });
        if label.is_some() {
            apply_dock_badge(label, mtm);
        }
    });
}

fn apply_dock_policy(hide_dock_icon: bool, keep_front: bool, mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    let policy = if hide_dock_icon {
        NSApplicationActivationPolicy::Accessory
    } else {
        NSApplicationActivationPolicy::Regular
    };
    let _ = app.setActivationPolicy(policy);
    if hide_dock_icon {
        apply_dock_badge(None, mtm);
    } else {
        refresh_dock_badge();
    }
    if keep_front {
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

fn sync_status_title(state: &State, mtm: MainThreadMarker) {
    if let Some(button) = state.status_item.button(mtm) {
        let title = super::format_status_title(&state.focus_title, state.badge_count);
        button.setTitle(&NSString::from_str(&title));
    }
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static SENDER: RefCell<Option<UnboundedSender<TrayAction>>> = const { RefCell::new(None) };
}

/// GPUI registers its delegate class at process startup, but only observes
/// applicationWillTerminate:, when cancellation is already too late. Add the
/// optional decision method before AppKit installs and queries that delegate.
pub(crate) fn install_quit_guard() -> anyhow::Result<()> {
    type Decision = extern "C-unwind" fn(&AnyObject, Sel, &NSApplication) -> NSApplicationTerminateReply;
    extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: &NSApplication) -> NSApplicationTerminateReply {
        SENDER.with(|slot| {
            if slot.try_borrow().is_ok_and(|sender| super::native_quit_allowed(sender.as_ref())) {
                NSApplicationTerminateReply::TerminateNow
            } else {
                NSApplicationTerminateReply::TerminateCancel
            }
        })
    }

    let delegate = AnyClass::get(c"GPUIApplicationDelegate")
        .ok_or_else(|| anyhow::anyhow!("GPUI application delegate is unavailable"))?;
    // SAFETY: applicationShouldTerminate: returns NSUInteger (Q on 64-bit
    // macOS) and receives self, _cmd and NSApplication. class_addMethod
    // takes an erased IMP and never replaces an existing implementation.
    let installed = unsafe {
        objc2::ffi::class_addMethod(
            std::ptr::from_ref(delegate).cast_mut(),
            sel!(applicationShouldTerminate:),
            std::mem::transmute::<Decision, Imp>(should_terminate),
            c"Q@:@".as_ptr(),
        )
    };
    anyhow::ensure!(installed.as_bool(), "could not register the native quit guard");
    Ok(())
}

#[test]
fn gpui_delegate_accepts_appkit_termination_requests() {
    install_quit_guard().unwrap();
    AnyClass::get(c"GPUIApplicationDelegate").unwrap()
        .verify_sel::<(&NSApplication,), NSApplicationTerminateReply>(sel!(applicationShouldTerminate:))
        .unwrap();
}

fn sync_minimize_button(state: &State) {
    let Some(binding) = state.orig_minimize_binding.as_ref() else {
        return;
    };
    let Some(button) = state.window.as_ref().and_then(|w| w.standardWindowButton(NSWindowButton::MiniaturizeButton)) else {
        return;
    };
    if state.enabled && !state.quitting {
        let target_obj: &AnyObject = &state.target;
        // SAFETY: `state.target` implements `onMinimizeButton:` and is detached
        // in `set_enabled(false)` and `prepare_quit()` before `target` drops.
        unsafe {
            button.setTarget(Some(target_obj));
            button.setAction(Some(sel!(onMinimizeButton:)));
        }
    } else {
        // SAFETY: Restores the button's original AppKit target and selector for this window.
        unsafe {
            button.setTarget(binding.target.as_deref());
            button.setAction(binding.action);
        }
    }
}

fn make_item(
    title: &str,
    tag: NSInteger,
    target: &FernTrayTarget,
    mtm: MainThreadMarker,
) -> Retained<NSMenuItem> {
    let item = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            Some(sel!(onTrayMenuItem:)),
            &NSString::from_str(""),
        )
    };
    item.setTag(tag);
    let target_obj: &AnyObject = target;
    unsafe { item.setTarget(Some(target_obj)) };
    item
}

fn rebuild_menu(
    menu: &NSMenu,
    target: &FernTrayTarget,
    labels: TrayLabels,
    always_on_top: bool,
    mtm: MainThreadMarker,
) {
    menu.removeAllItems();

    let show_item = make_item("Fern", TAG_ACTIVATE, target, mtm);
    menu.addItem(&show_item);
    menu.addItem(&NSMenuItem::separatorItem(mtm));

    let focus_root = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(labels.focus),
            None,
            &NSString::from_str(""),
        )
    };
    let focus_sub = NSMenu::new(mtm);
    focus_sub.addItem(&make_item(labels.start_pomo, TAG_START_POMO, target, mtm));
    focus_sub.addItem(&make_item(labels.stopwatch, TAG_START_STOPWATCH, target, mtm));
    focus_root.setSubmenu(Some(&focus_sub));
    menu.addItem(&focus_root);

    menu.addItem(&NSMenuItem::separatorItem(mtm));

    let top_item = make_item(labels.always_on_top, TAG_ALWAYS_ON_TOP, target, mtm);
    top_item.setState(if always_on_top { NSControlStateValueOn } else { NSControlStateValueOff });
    menu.addItem(&top_item);

    menu.addItem(&NSMenuItem::separatorItem(mtm));
    menu.addItem(&make_item(labels.quit, TAG_QUIT, target, mtm));
}

pub(super) fn prepare_channel() -> UnboundedReceiver<TrayAction> {
    let (tx, rx) = futures::channel::mpsc::unbounded();
    SENDER.with(|slot| *slot.borrow_mut() = Some(tx));
    rx
}

pub(super) fn init(_window: &Window, prefs: TrayPrefs, labels: TrayLabels) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let status_bar = NSStatusBar::systemStatusBar();
    let status_item = status_bar.statusItemWithLength(NSVariableStatusItemLength);
    apply_status_icon(&status_item, mtm);
    if let Some(button) = status_item.button(mtm) {
        button.setToolTip(Some(&NSString::from_str("Fern")));
    }

    let target: Retained<FernTrayTarget> = {
        let this = FernTrayTarget::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    };
    let menu = NSMenu::new(mtm);
    rebuild_menu(&menu, &target, labels, prefs.always_on_top, mtm);
    status_item.setMenu(Some(&menu));

    // SAFETY: The observer is removed before releasing the target.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
            &target,
            sel!(onAppDidBecomeActive:),
            Some(NSApplicationDidBecomeActiveNotification),
            None,
        );
    }
    let state = State {
        window: None,
        orig_minimize_binding: None,
        status_item,
        menu,
        target,
        enabled: prefs.minimize_to_tray,
        always_on_top: prefs.always_on_top,
        hide_dock_icon: prefs.hide_dock_icon,
        quitting: false,
        hiding_from_minimize: false,
        labels,
        last_tip: "Fern".to_owned(),
        focus_title: String::new(),
        badge_count: None,
    };
    if state.hide_dock_icon {
        apply_dock_policy(true, false, mtm);
    }

    STATE.with(|slot| {
        *slot.borrow_mut() = Some(state);
    });
}

pub(super) fn set_tooltip(tip: &str) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let Some(state) = borrow.as_mut() else { return };
        if state.last_tip == tip {
            return;
        }
        state.last_tip.clear();
        state.last_tip.push_str(tip);
        state.focus_title.clear();
        if let Some(title) = tip.strip_prefix("Fern — ") {
            state.focus_title.push_str(title);
        }
        if let Some(button) = state.status_item.button(mtm) {
            button.setToolTip(Some(&NSString::from_str(tip)));
        }
        sync_status_title(state, mtm);
    });
}

pub(super) fn set_hide_dock_icon(hide: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let Some(state) = borrow.as_mut() else { return };
        if state.hide_dock_icon == hide {
            return;
        }
        state.hide_dock_icon = hide;
        apply_dock_policy(hide, true, mtm);
    });
}

pub(super) fn set_badge_count(count: Option<usize>) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let Some(state) = borrow.as_mut() else { return };
        if state.badge_count == count {
            return;
        }
        state.badge_count = count;
        sync_status_title(state, mtm);
        apply_dock_badge(super::format_dock_badge(count, state.hide_dock_icon), mtm);
    });
}

pub(super) fn set_enabled(is_enabled: bool) {
    STATE.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            state.enabled = is_enabled;
            if !is_enabled {
                state.hiding_from_minimize = false;
            }
            sync_minimize_button(state);
        }
    });
}

pub(super) fn set_always_on_top(topmost: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let Some(state) = borrow.as_mut() else { return };
        state.always_on_top = topmost;
        rebuild_menu(&state.menu, &state.target, state.labels, topmost, mtm);
    });
}

pub(super) fn update_labels(labels: TrayLabels) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let Some(state) = borrow.as_mut() else { return };
        state.labels = labels;
        rebuild_menu(&state.menu, &state.target, labels, state.always_on_top, mtm);
    });
}

pub(super) fn set_minimize_target(window: Option<&Window>) {
    let next = window.and_then(desktop_common::sticky_windows::macos_ns_window);
    STATE.with(|slot| {
        let mut borrow = slot.borrow_mut();
        let Some(state) = borrow.as_mut() else { return };
        let center = NSNotificationCenter::defaultCenter();
        state.hiding_from_minimize = false;
        if let Some(previous) = &state.window {
            // SAFETY: This removes only our selector for the previous workspace.
            unsafe {
                center.removeObserver_name_object(
                    &state.target, Some(NSWindowDidMiniaturizeNotification), Some(previous),
                );
            }
            let enabled = state.enabled;
            state.enabled = false;
            sync_minimize_button(state);
            state.enabled = enabled;
        }
        state.window = next;
        state.orig_minimize_binding = None;
        if let Some(window) = &state.window {
            state.orig_minimize_binding = window.standardWindowButton(NSWindowButton::MiniaturizeButton)
                .map(|button| MinimizeButtonBinding { target: button.target(), action: button.action() });
            // SAFETY: The target implements this selector and outlives the registration.
            unsafe {
                center.addObserver_selector_name_object(
                    &state.target, sel!(onWindowDidMiniaturize:),
                    Some(NSWindowDidMiniaturizeNotification), Some(window),
                );
            }
            sync_minimize_button(state);
        }
    });
}

pub(super) fn hide_to_tray_if_enabled(window: &Window) -> bool {
    let enabled = STATE.with(|slot| slot.try_borrow().is_ok_and(|s| {
        s.as_ref().is_some_and(|s| s.enabled && !s.quitting)
    }));
    if !enabled {
        return false;
    }
    let Some(window) = desktop_common::sticky_windows::macos_ns_window(window) else { return false };
    window.orderOut(None);
    true
}

pub(super) fn restore_window(window: &Window) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let Some(window) = desktop_common::sticky_windows::macos_ns_window(window) else { return false };
    STATE.with(|slot| {
        if let Ok(mut borrow) = slot.try_borrow_mut() && let Some(state) = borrow.as_mut() {
            state.hiding_from_minimize = false;
        }
    });
    let app = NSApplication::sharedApplication(mtm);
    app.unhide(None);
    // `activateIgnoringOtherApps(true)` works on macOS 12+ (`activate` is 14+ only)
    // and reliably brings the window to front from global hotkeys.
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    if window.isMiniaturized() {
        window.deminiaturize(None);
    }
    window.makeKeyAndOrderFront(None);
    true
}

pub(super) fn prepare_quit() {
    let state = STATE.with(|slot| slot.borrow_mut().take());
    if let Some(mut state) = state {
        let was_enabled = state.enabled;
        state.quitting = true;
        if was_enabled {
            sync_minimize_button(&state);
        }
        let target_obj: &AnyObject = &state.target;
        // SAFETY: `state.target` was registered as an observer in `init()`.
        unsafe {
            NSNotificationCenter::defaultCenter().removeObserver(target_obj);
        }
        state.status_item.setMenu(None);
        state.menu.removeAllItems();
        NSStatusBar::systemStatusBar().removeStatusItem(&state.status_item);
        if let Some(mtm) = MainThreadMarker::new() {
            apply_dock_badge(None, mtm);
        }
    }
    SENDER.with(|slot| *slot.borrow_mut() = None);
}
