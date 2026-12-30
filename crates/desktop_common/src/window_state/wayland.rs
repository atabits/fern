//! GPUI 0.2.2 divides the output mode by the integer wl_output scale.
//! A fractional-scale compositor advertises the actual logical size via
//! xdg-output. Use a short-lived connection for this read-only snapshot.

use std::collections::HashMap;

use gpui::{Pixels, Size, px, size};
use wayland_client::protocol::{wl_output::WlOutput, wl_registry};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1::ZxdgOutputManagerV1, zxdg_output_v1};

pub(super) type LogicalSizes = HashMap<String, Size<Pixels>>;

#[derive(Default)]
struct Output {
    name: Option<String>,
    size: Option<Size<Pixels>>,
}

#[derive(Default)]
struct Snapshot {
    manager: Option<ZxdgOutputManagerV1>,
    outputs: Vec<WlOutput>,
    logical: Vec<Output>,
}

delegate_noop!(Snapshot: ignore WlOutput);
delegate_noop!(Snapshot: ZxdgOutputManagerV1);

impl Dispatch<wl_registry::WlRegistry, ()> for Snapshot {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global { name, interface, version } = event {
            match interface.as_str() {
                "wl_output" => state.outputs.push(registry.bind(name, version.min(2), queue, ())),
                // Version 2 supplies connector names for matching GPUI displays.
                "zxdg_output_manager_v1" if version >= 2 => state.manager = Some(registry.bind(name, 2, queue, ())),
                _ => {}
            }
        }
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, usize> for Snapshot {
    fn event(
        state: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        index: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let output = &mut state.logical[*index];
        match event {
            zxdg_output_v1::Event::Name { name } => output.name = Some(name),
            zxdg_output_v1::Event::LogicalSize { width, height } if width > 0 && height > 0 => {
                output.size = Some(size(px(width as f32), px(height as f32)));
            }
            _ => {}
        }
    }
}

pub(super) fn query() -> Option<LogicalSizes> {
    // A supplied socket descriptor belongs exclusively to the app connection.
    if std::env::var_os("WAYLAND_SOCKET").is_some() {
        return None;
    }
    let connection = Connection::connect_to_env().ok()?;
    let mut queue = connection.new_event_queue::<Snapshot>();
    let handle = queue.handle();
    let mut state = Snapshot::default();
    let _registry = connection.display().get_registry(&handle, ());
    queue.roundtrip(&mut state).ok()?;
    let manager = state.manager.take()?;
    for output in &state.outputs {
        manager.get_xdg_output(output, &handle, state.logical.len());
        state.logical.push(Output::default());
    }
    queue.roundtrip(&mut state).ok()?;
    let sizes = state
        .logical
        .into_iter()
        .filter_map(|output| Some((display_id(&output.name?), output.size?)))
        .collect::<LogicalSizes>();
    (!sizes.is_empty()).then_some(sizes)
}

// Same stable UUID as gpui_linux's WaylandDisplay::uuid.
fn display_id(name: &str) -> String {
    uuid::Uuid::new_v5(&uuid::Uuid::NAMESPACE_DNS, name.as_bytes()).to_string()
}

#[test]
fn connector_id_matches_gpui_wayland_display() {
    assert_eq!(display_id("DP-1"), "09e7b298-aad0-546d-a4de-adcb9106fd7d");
}
