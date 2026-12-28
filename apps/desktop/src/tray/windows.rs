//! Windows notification area (system tray) backend using `Shell_NotifyIconW`.

use std::cell::{Cell, RefCell};

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender};
use gpui::Window;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    DefSubclassProc, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, RemoveWindowSubclass,
    SetWindowSubclass, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DestroyIcon, DestroyMenu, DestroyWindow, GetCursorPos, GetSystemMetrics,
    HICON, IDI_APPLICATION, IMAGE_ICON, IsIconic, IsWindowVisible,
    LR_DEFAULTCOLOR, LoadIconW, LoadImageW, MF_CHECKED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, PostMessageW, RegisterWindowMessageW, SIZE_MINIMIZED, SM_CXSMICON,
    SM_CYSMICON, SW_HIDE, SW_RESTORE, SW_SHOW,
    SetForegroundWindow, ShowWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_LBUTTONUP, WM_NCDESTROY, WM_NULL,
    WM_RBUTTONUP, WM_SETTINGCHANGE, WM_SIZE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use super::{TrayAction, TrayLabels, TrayPrefs};
use crate::i18n;

const SUBCLASS_ID: usize = 0xFE7B;
const TRAY_INPUT: u32 = WM_APP + 1;
const HIDE_MINIMIZED: u32 = WM_APP + 2;
const OPEN_CONTEXT_MENU: u32 = WM_APP + 3;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

const CMD_START_POMO: usize = 1001;
const CMD_START_STOPWATCH: usize = 1002;
const CMD_ALWAYS_ON_TOP: usize = 1003;
const CMD_QUIT: usize = 1004;

#[derive(Clone, Copy, PartialEq, Eq)]
struct IconSpec {
    cx: i32,
    cy: i32,
}

#[derive(Clone, Copy)]
struct AddedIcon {
    added: bool,
    v4: bool,
    owned_icon: Option<HICON>,
    spec: Option<IconSpec>,
}

#[derive(Clone, Copy)]
struct State {
    hwnd: HWND,
    enabled: bool,
    hidden_in_tray: bool,
    icon_added: bool,
    v4: bool,
    always_on_top: bool,
    owned_icon: Option<HICON>,
    icon_spec: Option<IconSpec>,
    quitting: bool,
    menu_open: bool,
    taskbar_created: u32,
    activate_instance: u32,
    reload_data: u32,
}

thread_local! {
    // The hidden native window receives tray events and IPC even with no
    // workspaces. Only a sole workspace can be minimized into the tray.
    static MINIMIZE_TARGET: Cell<Option<HWND>> = const { Cell::new(None) };
    static STATE: Cell<Option<State>> = const { Cell::new(None) };
    static LABELS: RefCell<TrayLabels> = RefCell::new(TrayLabels::from_strings(i18n::Locale::En.strings()));
    static SENDER: RefCell<Option<UnboundedSender<TrayAction>>> = const { RefCell::new(None) };
    static LAST_TIP: RefCell<String> = const { RefCell::new(String::new()) };
}

fn clear_tip_cache() {
    LAST_TIP.with(|last| last.borrow_mut().clear());
}

pub(super) fn set_tooltip(tip: &str) {
    // Check icon state before mutating LAST_TIP so early calls cannot poison the cache.
    let Some(state) = STATE.get() else {
        return;
    };
    if !state.icon_added {
        return;
    }
    let unchanged = LAST_TIP.with(|last| *last.borrow() == tip);
    if unchanged {
        return;
    }
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: state.hwnd,
        uID: 1,
        uFlags: NIF_TIP | NIF_SHOWTIP,
        ..Default::default()
    };
    let max = data.szTip.len() - 1;
    for (slot, unit) in data.szTip.iter_mut().take(max).zip(tip.encode_utf16()) {
        *slot = unit;
    }
    if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool() {
        LAST_TIP.with(|last| {
            let mut last = last.borrow_mut();
            last.clear();
            last.push_str(tip);
        });
    }
}

pub(super) fn set_enabled(is_enabled: bool) {
    if let Some(mut state) = STATE.get() {
        state.enabled = is_enabled;
        STATE.set(Some(state));
    }
}

pub(super) fn set_always_on_top(topmost: bool) {
    if let Some(mut state) = STATE.get() {
        state.always_on_top = topmost;
        STATE.set(Some(state));
    }
}

fn hide(hwnd: HWND) -> bool {
    let Some(mut state) = STATE.get() else {
        return false;
    };
    if state.quitting {
        return false;
    }
    if !state.icon_added {
        let icon = add_icon(state.hwnd);
        destroy_owned_icon(&mut state.owned_icon);
        state.icon_added = icon.added;
        state.v4 = icon.v4;
        state.owned_icon = icon.owned_icon;
        state.icon_spec = icon.spec;
    }
    if !state.icon_added {
        return false;
    }
    state.hidden_in_tray = true;
    STATE.set(Some(state));
    let _ = unsafe { ShowWindow(hwnd, SW_HIDE) };
    true
}

pub(super) fn hide_to_tray_if_enabled(window: &Window) -> bool {
    let Some(state) = STATE.get() else {
        return false;
    };
    if !state.enabled || state.quitting {
        return false;
    }
    desktop_common::win32::hwnd_from_window(window).is_some_and(hide)
}

pub(super) fn prepare_quit() {
    if let Some(mut state) = STATE.get() {
        state.quitting = true;
        STATE.set(Some(state));
    }
    set_minimize_target(None);
    remove_icon();
    if let Some(state) = STATE.get() {
        let _ = unsafe { DestroyWindow(state.hwnd) };
    }
}

pub(super) fn restore_window(window: &Window) -> bool {
    let Some(hwnd) = desktop_common::win32::hwnd_from_window(window) else { return false };
    let Some(mut state) = STATE.get() else {
        return false;
    };
    state.hidden_in_tray = false;
    STATE.set(Some(state));
    restore(hwnd);
    true
}

pub(super) fn update_labels(labels: TrayLabels) {
    LABELS.with(|slot| *slot.borrow_mut() = labels);
}

pub(super) fn register_ipc_window(dir: &std::path::Path) {
    if let Some(state) = STATE.get() {
        crate::single_instance::register_ipc_window(dir, state.hwnd);
    }
}

pub(super) fn prepare_channel() -> UnboundedReceiver<TrayAction> {
    let (tx, rx) = futures::channel::mpsc::unbounded();
    SENDER.with(|slot| *slot.borrow_mut() = Some(tx));
    rx
}

pub(super) fn init(_window: &Window, prefs: TrayPrefs, labels: TrayLabels) {
    // A hidden top-level window also receives the TaskbarCreated broadcast
    // when Explorer restarts. A message-only window would miss it.
    let hwnd = match unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW, w!("STATIC"), w!("Fern"), WS_POPUP,
            0, 0, 0, 0, None, None, None, None,
        )
    } {
        Ok(hwnd) => hwnd,
        Err(err) => {
            desktop_common::logging::log_error("tray", format!("failed to create tray window: {err}"));
            return;
        }
    };
    if !unsafe { SetWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID, 0) }.as_bool() {
        let _ = unsafe { DestroyWindow(hwnd) };
        desktop_common::logging::log_error("tray", "failed to install the notification area handler");
        return;
    }
    update_labels(labels);
    let icon = add_icon(hwnd);
    if let Ok(dir) = crate::data_dir() {
        crate::single_instance::register_ipc_window(&dir, hwnd);
    }
    STATE.set(Some(State {
        hwnd,
        enabled: prefs.minimize_to_tray,
        hidden_in_tray: false,
        icon_added: icon.added,
        v4: icon.v4,
        always_on_top: prefs.always_on_top,
        owned_icon: icon.owned_icon,
        icon_spec: icon.spec,
        quitting: false,
        menu_open: false,
        taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
        activate_instance: crate::single_instance::activate_message(),
        reload_data: crate::single_instance::reload_message(),
    }));
}

fn destroy_owned_icon(slot: &mut Option<HICON>) {
    if let Some(hicon) = slot.take() {
        let _ = unsafe { DestroyIcon(hicon) };
    }
}

fn current_icon_spec() -> IconSpec {
    IconSpec {
        cx: unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16),
        cy: unsafe { GetSystemMetrics(SM_CYSMICON) }.max(16),
    }
}

fn load_tray_icon_for_spec(spec: IconSpec) -> Option<(HICON, Option<HICON>)> {
    // winresource::set_icon embeds Fern's multi-size application icon as resource 1.
    let resource = PCWSTR(std::ptr::without_provenance(1));
    if let Ok(module) = unsafe { GetModuleHandleW(PCWSTR::null()) } {
        let instance = Some(HINSTANCE(module.0));
        // LoadImageW without LR_SHARED returns an owned icon. LoadIconW fallbacks are shared.
        if let Ok(handle) = unsafe {
            LoadImageW(instance, resource, IMAGE_ICON, spec.cx, spec.cy, LR_DEFAULTCOLOR)
        } {
            let icon = HICON(handle.0);
            return Some((icon, Some(icon)));
        }
        if let Ok(icon) = unsafe { LoadIconW(instance, resource) } {
            return Some((icon, None));
        }
    }
    unsafe { LoadIconW(None, IDI_APPLICATION) }.ok().map(|icon| (icon, None))
}

fn refresh_icon(state: &mut State) {
    let spec = current_icon_spec();
    if state.icon_spec == Some(spec) {
        return;
    }
    let Some((icon, owned)) = load_tray_icon_for_spec(spec) else {
        return;
    };
    let mut data = icon_data(state.hwnd);
    data.uFlags = NIF_ICON;
    data.hIcon = icon;
    if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool() {
        destroy_owned_icon(&mut state.owned_icon);
        state.owned_icon = owned;
        state.icon_spec = Some(spec);
    } else if let Some(hicon) = owned {
        let _ = unsafe { DestroyIcon(hicon) };
    }
}

fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}

fn add_icon(hwnd: HWND) -> AddedIcon {
    clear_tip_cache();
    let spec = current_icon_spec();
    let Some((icon, owned)) = load_tray_icon_for_spec(spec) else {
        return AddedIcon { added: false, v4: false, owned_icon: None, spec: None };
    };
    let mut data = icon_data(hwnd);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = TRAY_INPUT;
    data.hIcon = icon;
    for (target, character) in data.szTip.iter_mut().zip("Fern".encode_utf16()) {
        *target = character;
    }
    if !unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool() {
        if let Some(hicon) = owned {
            let _ = unsafe { DestroyIcon(hicon) };
        }
        return AddedIcon { added: false, v4: false, owned_icon: None, spec: None };
    }
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    let v4 = unsafe { Shell_NotifyIconW(NIM_SETVERSION, &data) }.as_bool();
    AddedIcon { added: true, v4, owned_icon: owned, spec: Some(spec) }
}

fn remove_icon() {
    clear_tip_cache();
    if let Some(mut state) = STATE.get()
        && state.icon_added
    {
        state.icon_added = false;
        state.icon_spec = None;
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &icon_data(state.hwnd)) };
        destroy_owned_icon(&mut state.owned_icon);
        STATE.set(Some(state));
    }
}

fn restore(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

fn to_wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn show_context_menu(hwnd: HWND, is_always_on_top: bool) {
    let labels = LABELS.with(|l| *l.borrow());
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else { return };
    let Ok(focus_menu) = (unsafe { CreatePopupMenu() }) else {
        let _ = unsafe { DestroyMenu(menu) };
        return;
    };

    let start_pomo = to_wide(labels.start_pomo);
    let stopwatch = to_wide(labels.stopwatch);
    let focus = to_wide(labels.focus);
    let always_on_top = to_wide(labels.always_on_top);
    let quit = to_wide(labels.quit);

    unsafe {
        let _ = AppendMenuW(focus_menu, MF_STRING, CMD_START_POMO, PCWSTR(start_pomo.as_ptr()));
        let _ = AppendMenuW(focus_menu, MF_STRING, CMD_START_STOPWATCH, PCWSTR(stopwatch.as_ptr()));
        if AppendMenuW(menu, MF_POPUP, focus_menu.0 as usize, PCWSTR(focus.as_ptr())).is_err() {
            let _ = DestroyMenu(focus_menu);
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let topmost_flag = if is_always_on_top { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(menu, MF_STRING | topmost_flag, CMD_ALWAYS_ON_TOP, PCWSTR(always_on_top.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, PCWSTR(quit.as_ptr()));
    }

    let mut pt = POINT::default();
    let _ = unsafe { GetCursorPos(&mut pt) };
    let _ = unsafe { SetForegroundWindow(hwnd) };
    let selected = unsafe {
        TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        )
    };
    let _ = unsafe { PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };
    let _ = unsafe { DestroyMenu(menu) };

    let action = match selected.0 as usize {
        CMD_START_POMO => Some(TrayAction::StartPomo),
        CMD_START_STOPWATCH => Some(TrayAction::StartStopwatch),
        CMD_ALWAYS_ON_TOP => Some(TrayAction::ToggleAlwaysOnTop),
        CMD_QUIT => Some(TrayAction::Quit),
        _ => None,
    };
    if let Some(action) = action {
        send_action(action);
    }
}

fn send_action(action: TrayAction) {
    SENDER.with(|slot| {
        if let Some(tx) = slot.borrow().as_ref() {
            let _ = tx.unbounded_send(action);
        }
    });
}

pub(super) fn set_minimize_target(window: Option<&Window>) {
    let next = window.and_then(desktop_common::win32::hwnd_from_window);
    if MINIMIZE_TARGET.get() == next {
        return;
    }
    if let Some(hwnd) = MINIMIZE_TARGET.take() {
        let _ = unsafe { RemoveWindowSubclass(hwnd, Some(minimize_proc), SUBCLASS_ID) };
        if let Some(mut state) = STATE.get() && state.hidden_in_tray {
            state.hidden_in_tray = false;
            STATE.set(Some(state));
            restore(hwnd);
        }
    }
    if let Some(hwnd) = next
        && unsafe { SetWindowSubclass(hwnd, Some(minimize_proc), SUBCLASS_ID, 0) }.as_bool()
    {
        MINIMIZE_TARGET.set(Some(hwnd));
    }
}

unsafe extern "system" fn minimize_proc(
    hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize,
) -> LRESULT {
    match message {
        WM_SIZE if wparam.0 == SIZE_MINIMIZED as usize => {
            let _ = unsafe { PostMessageW(Some(hwnd), HIDE_MINIMIZED, WPARAM(0), LPARAM(0)) };
        }
        HIDE_MINIMIZED => {
            if STATE.get().is_some_and(|s| s.enabled && !s.hidden_in_tray)
                && unsafe { IsIconic(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() }
            {
                hide(hwnd);
            }
            return LRESULT(0);
        }
        WM_NCDESTROY => {
            MINIMIZE_TARGET.set(None);
            if let Some(mut state) = STATE.get() {
                state.hidden_in_tray = false;
                STATE.set(Some(state));
            }
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(minimize_proc), SUBCLASS_ID) };
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if let Some(mut state) = STATE.get() {
        match message {
            WM_CLOSE if !state.quitting => return LRESULT(0),
            OPEN_CONTEXT_MENU => {
                if !state.menu_open && !state.quitting {
                    state.menu_open = true;
                    let topmost = state.always_on_top;
                    STATE.set(Some(state));
                    show_context_menu(hwnd, topmost);
                    if let Some(mut latest) = STATE.get() {
                        latest.menu_open = false;
                        STATE.set(Some(latest));
                    }
                }
                return LRESULT(0);
            }
            TRAY_INPUT if state.icon_added => {
                let event = lparam.0 as u32 & 0xffff;
                let is_select = if state.v4 {
                    matches!(event, NIN_SELECT | NIN_KEYSELECT)
                } else {
                    event == WM_LBUTTONUP
                };
                let is_context = if state.v4 {
                    event == WM_CONTEXTMENU
                } else {
                    event == WM_RBUTTONUP
                };
                if is_select {
                    send_action(TrayAction::Activate);
                } else if is_context && !state.menu_open {
                    let _ = unsafe { PostMessageW(Some(hwnd), OPEN_CONTEXT_MENU, WPARAM(0), LPARAM(0)) };
                }
                return LRESULT(0);
            }
            WM_SETTINGCHANGE if state.icon_added => {
                refresh_icon(&mut state);
                STATE.set(Some(state));
            }
            WM_NCDESTROY => {
                STATE.set(None);
                clear_tip_cache();
                SENDER.with(|slot| *slot.borrow_mut() = None);
                if state.icon_added {
                    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd)) };
                }
                destroy_owned_icon(&mut state.owned_icon);
                let _ = unsafe { RemoveWindowSubclass(hwnd, Some(subclass_proc), SUBCLASS_ID) };
            }
            msg if state.taskbar_created != 0 && msg == state.taskbar_created => {
                clear_tip_cache();
                let icon = add_icon(hwnd);
                destroy_owned_icon(&mut state.owned_icon);
                state.icon_added = icon.added;
                state.v4 = icon.v4;
                state.owned_icon = icon.owned_icon;
                state.icon_spec = icon.spec;
                STATE.set(Some(state));
                if !icon.added && state.hidden_in_tray {
                    send_action(TrayAction::Activate);
                }
            }
            msg if state.activate_instance != 0 && msg == state.activate_instance => {
                send_action(TrayAction::Ipc);
                return LRESULT(0);
            }
            msg if state.reload_data != 0 && msg == state.reload_data => {
                send_action(TrayAction::Reload);
                return LRESULT(0);
            }
            _ => {}
        }
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

#[test]
fn tray_loads_the_green_application_icon_at_small_and_scaled_sizes() {
    use windows::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, GetPixel, SelectObject};
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};

    for size in [16, 20, 24, 32] {
        let (icon, mut owned) = load_tray_icon_for_spec(IconSpec { cx: size, cy: size })
            .expect("Fern's embedded icon must load");
        assert!(!icon.is_invalid());
        assert_eq!(owned, Some(icon), "unexpected shared fallback at {size}px");
        // Sample the green background away from the white leaf and transparent corners.
        let [red, green, blue, _] = unsafe {
            let mut info = ICONINFO::default();
            GetIconInfo(icon, &mut info).expect("tray icon bitmap");
            let dc = CreateCompatibleDC(None);
            let previous = SelectObject(dc, info.hbmColor.into());
            let color = GetPixel(dc, size / 4, size / 4);
            SelectObject(dc, previous);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(info.hbmColor.into());
            let _ = DeleteObject(info.hbmMask.into());
            color.0.to_le_bytes()
        };
        destroy_owned_icon(&mut owned);
        assert!(owned.is_none());
        assert!(green > red && green > blue, "expected a green background at {size}px");
    }
}
