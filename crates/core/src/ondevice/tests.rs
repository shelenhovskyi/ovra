use std::sync::Arc;

use serde_json::json;

use crate::Core;
use crate::fakes::{FakeOnDevice, MemoryProjects};
use crate::protocol::ondevice::{OnDeviceEvent, OnDeviceResponse, OnDeviceState};
use crate::protocol::{ErrorCode, Event, OkResponse, Request, Response};

fn core_with(here: Option<Arc<FakeOnDevice>>) -> Core {
    let builder = Core::builder("test").projects(Arc::new(MemoryProjects::default()));
    match here {
        Some(here) => builder.on_device(here).build(),
        None => builder.build(),
    }
}

async fn call(core: &Core, json: serde_json::Value) -> Result<Response, ErrorCode> {
    let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request).await.map_err(|e| e.code)
}

async fn state(core: &Core, json: serde_json::Value) -> OnDeviceState {
    match call(core, json).await {
        Ok(Response::OnDevice(OnDeviceResponse::State(state))) => state,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_computer_without_either_says_so_and_cannot_listen() {
    let core = core_with(None);
    let now = state(&core, json!({"method": "ondevice.get"})).await;
    assert_eq!(
        now,
        OnDeviceState {
            dictation: false,
            model: false,
            names: true
        }
    );
    let listen = call(&core, json!({"method": "ondevice.listen"})).await;
    assert_eq!(listen, Err(ErrorCode::Unavailable));
}

#[tokio::test]
async fn the_names_switch_is_kept() {
    let core = core_with(Some(Arc::new(FakeOnDevice::hearing(""))));
    let off = state(
        &core,
        json!({"method": "ondevice.set_names", "params": {"on": false}}),
    )
    .await;
    assert!(off.dictation && off.model && !off.names);
    assert!(!state(&core, json!({"method": "ondevice.get"})).await.names);
    let on = state(
        &core,
        json!({"method": "ondevice.set_names", "params": {"on": true}}),
    )
    .await;
    assert!(on.names);
}

#[tokio::test]
async fn listening_tells_every_word_then_stops_when_asked() {
    let here = Arc::new(FakeOnDevice::hearing("fix the export"));
    let core = core_with(Some(here.clone()));
    let mut rx = core.subscribe();
    let ok = Ok(Response::Ok(OkResponse::Ok));
    assert_eq!(call(&core, json!({"method": "ondevice.listen"})).await, ok);
    assert!(here.listening());
    assert_eq!(call(&core, json!({"method": "ondevice.stop"})).await, ok);
    assert!(!here.listening());
    let mut seen = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let Event::OnDevice(e) = event {
            seen.push(e);
        }
    }
    let heard = |t: &str| OnDeviceEvent::Heard { text: t.into() };
    assert_eq!(
        seen,
        vec![
            heard("fix"),
            heard("fix the"),
            heard("fix the export"),
            OnDeviceEvent::Stopped { problem: None },
        ]
    );
}
