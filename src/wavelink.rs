use crate::mmdevice;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::io::ErrorKind;
use std::net::{SocketAddr, TcpStream};
use std::os::windows::io::AsRawSocket;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tungstenite::http::Uri;
use tungstenite::{client, ClientRequestBuilder, Error as WsError, Message, WebSocket};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::Networking::WinSock::{
    WSACloseEvent, WSACreateEvent, WSAEnumNetworkEvents, WSAEventSelect, FD_CLOSE, FD_READ,
    SOCKET, WSANETWORKEVENTS,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const WM_APP_STATE_UPDATED: u32 = 0x8001; // WM_APP + 1

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MainOutput {
    pub output_device_id: String,
    #[serde(default)]
    pub output_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub level: f32,
    #[serde(default)]
    pub is_muted: bool,
    #[serde(default)]
    pub mix_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputDevice {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub device_type: String,
    #[serde(default)]
    pub outputs: Vec<Output>,
    #[serde(skip)]
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mix {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub level: f32,
    #[serde(default)]
    pub is_muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelMix {
    pub id: String,
    #[serde(default)]
    pub level: f32,
    #[serde(default)]
    pub is_muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub id: String,
    pub name: String,
    #[serde(rename = "type", default)]
    pub channel_type: String,
    #[serde(default)]
    pub level: f32,
    #[serde(default)]
    pub is_muted: bool,
    #[serde(default)]
    pub mixes: Vec<ChannelMix>,
}

#[derive(Debug, Clone, Default)]
pub struct WaveLinkState {
    pub connected: bool,
    pub app_version: String,
    pub main_output: Option<MainOutput>,
    pub output_devices: Vec<OutputDevice>,
    pub mixes: Vec<Mix>,
    pub channels: Vec<Channel>,
}

impl WaveLinkState {
    pub fn active_output(&self) -> Option<(&OutputDevice, &Output)> {
        if let Some(main) = &self.main_output {
            if let Some(dev) = self
                .output_devices
                .iter()
                .find(|d| d.id == main.output_device_id)
            {
                if let Some(out) = dev
                    .outputs
                    .iter()
                    .find(|o| main.output_id.is_empty() || o.id == main.output_id)
                    .or_else(|| dev.outputs.first())
                {
                    return Some((dev, out));
                }
            }
        }
        for dev in &self.output_devices {
            if let Some(out) = dev.outputs.iter().find(|o| !o.mix_id.is_empty()) {
                return Some((dev, out));
            }
        }
        self.output_devices
            .first()
            .and_then(|d| d.outputs.first().map(|o| (d, o)))
    }

    pub fn active_mix_id(&self, preferred: Option<&str>) -> Option<String> {
        if let Some(pref) = preferred {
            if self.mixes.iter().any(|m| m.id == pref) {
                return Some(pref.to_string());
            }
        }
        if let Some(personal) = self
            .mixes
            .iter()
            .find(|m| m.name.eq_ignore_ascii_case("Personal Mix"))
        {
            return Some(personal.id.clone());
        }
        self.mixes.first().map(|m| m.id.clone())
    }

    pub fn apply_output_devices(&mut self, mut devices: Vec<OutputDevice>, main: Option<MainOutput>) {
        for dev in &mut devices {
            dev.display_name = mmdevice::resolve_display_name(&dev.id, &dev.name);
        }
        self.output_devices = devices;
        if main.is_some() {
            self.main_output = main;
        }
    }

    pub fn apply_partial_output_device(&mut self, val: &Value) -> bool {
        let Some(dev_id) = val.get("id").and_then(Value::as_str) else {
            return false;
        };
        let Some(dev) = self.output_devices.iter_mut().find(|d| d.id == dev_id) else {
            return false;
        };
        if let Some(name) = val.get("name").and_then(Value::as_str) {
            dev.name = name.to_string();
            dev.display_name = mmdevice::resolve_display_name(&dev.id, &dev.name);
        }
        if let Some(outputs) = val.get("outputs").and_then(Value::as_array) {
            for po in outputs {
                let Some(oid) = po.get("id").and_then(Value::as_str) else {
                    continue;
                };
                if let Some(out) = dev.outputs.iter_mut().find(|o| o.id == oid) {
                    if let Some(lvl) = po.get("level").and_then(Value::as_f64) {
                        out.level = lvl as f32;
                    }
                    if let Some(muted) = po.get("isMuted").and_then(Value::as_bool) {
                        out.is_muted = muted;
                    }
                    if let Some(mix_id) = po.get("mixId").and_then(Value::as_str) {
                        out.mix_id = mix_id.to_string();
                    }
                }
            }
        }
        true
    }

    pub fn apply_partial_channel(&mut self, val: &Value) -> bool {
        let Some(ch_id) = val.get("id").and_then(Value::as_str) else {
            return false;
        };
        let Some(ch) = self.channels.iter_mut().find(|c| c.id == ch_id) else {
            return false;
        };
        if let Some(name) = val.get("name").and_then(Value::as_str) {
            ch.name = name.to_string();
        }
        if let Some(lvl) = val.get("level").and_then(Value::as_f64) {
            ch.level = lvl as f32;
        }
        if let Some(muted) = val.get("isMuted").and_then(Value::as_bool) {
            ch.is_muted = muted;
        }
        if let Some(mixes) = val.get("mixes").and_then(Value::as_array) {
            for pm in mixes {
                let Some(mid) = pm.get("id").and_then(Value::as_str) else {
                    continue;
                };
                if let Some(existing) = ch.mixes.iter_mut().find(|m| m.id == mid) {
                    if let Some(lvl) = pm.get("level").and_then(Value::as_f64) {
                        existing.level = lvl as f32;
                    }
                    if let Some(muted) = pm.get("isMuted").and_then(Value::as_bool) {
                        existing.is_muted = muted;
                    }
                } else {
                    ch.mixes.push(ChannelMix {
                        id: mid.to_string(),
                        level: pm.get("level").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                        is_muted: pm.get("isMuted").and_then(Value::as_bool).unwrap_or(false),
                    });
                }
            }
        }
        true
    }

    pub fn apply_partial_mix(&mut self, val: &Value) -> bool {
        let Some(mix_id) = val.get("id").and_then(Value::as_str) else {
            return false;
        };
        let Some(mix) = self.mixes.iter_mut().find(|m| m.id == mix_id) else {
            return false;
        };
        if let Some(name) = val.get("name").and_then(Value::as_str) {
            mix.name = name.to_string();
        }
        if let Some(lvl) = val.get("level").and_then(Value::as_f64) {
            mix.level = lvl as f32;
        }
        if let Some(muted) = val.get("isMuted").and_then(Value::as_bool) {
            mix.is_muted = muted;
        }
        true
    }
}

#[derive(Debug, Clone)]
pub enum WlCommand {
    SwitchOutput {
        device_id: String,
        output_id: String,
    },
    SetOutputVolume {
        device_id: String,
        output_id: String,
        level: f32,
    },
    SetOutputMute {
        device_id: String,
        output_id: String,
        is_muted: bool,
    },
    SetChannelMixVolume {
        channel_id: String,
        mix_id: String,
        level: f32,
    },
    SetChannelMixMute {
        channel_id: String,
        mix_id: String,
        is_muted: bool,
    },
    Reconnect,
}

fn enqueue_coalesced(queue: &mut VecDeque<WlCommand>, cmd: WlCommand) {
    match &cmd {
        WlCommand::SetOutputVolume {
            device_id,
            output_id,
            level,
        } => {
            for item in queue.iter_mut() {
                if let WlCommand::SetOutputVolume {
                    device_id: d,
                    output_id: o,
                    level: l,
                } = item
                {
                    if d == device_id && o == output_id {
                        *l = *level;
                        return;
                    }
                }
            }
        }
        WlCommand::SetChannelMixVolume {
            channel_id,
            mix_id,
            level,
        } => {
            for item in queue.iter_mut() {
                if let WlCommand::SetChannelMixVolume {
                    channel_id: c,
                    mix_id: m,
                    level: l,
                } = item
                {
                    if c == channel_id && m == mix_id {
                        *l = *level;
                        return;
                    }
                }
            }
        }
        _ => {}
    }
    queue.push_back(cmd);
}

#[derive(Clone)]
pub struct WaveLinkHandle {
    pub state: Arc<Mutex<WaveLinkState>>,
    queue: Arc<Mutex<VecDeque<WlCommand>>>,
    cmd_event: usize,
    stop_event: usize,
}

impl WaveLinkHandle {
    pub fn with_state<R>(&self, f: impl FnOnce(&WaveLinkState) -> R) -> R {
        let st = self.state.lock().unwrap();
        f(&st)
    }

    pub fn active_output_summary(&self) -> (bool, Option<(String, f32, bool)>) {
        let st = self.state.lock().unwrap();
        if !st.connected {
            return (false, None);
        }
        let active = st.active_output().map(|(dev, out)| {
            let name = if dev.display_name.is_empty() {
                dev.name.clone()
            } else {
                dev.display_name.clone()
            };
            (name, out.level, out.is_muted)
        });
        (true, active)
    }

    pub fn send(&self, cmd: WlCommand) {
        // Apply optimistic local update for instant UI/OSD responsiveness
        {
            let mut st = self.state.lock().unwrap();
            match &cmd {
                WlCommand::SwitchOutput {
                    device_id,
                    output_id,
                } => {
                    let mut active_mix = st
                        .active_output()
                        .map(|(_, o)| o.mix_id.clone())
                        .unwrap_or_default();
                    if active_mix.is_empty() {
                        active_mix = st
                            .active_mix_id(None)
                            .unwrap_or_else(|| "PCM_IN_01_V_00_SD1".to_string());
                    }
                    for dev in &mut st.output_devices {
                        for out in &mut dev.outputs {
                            if dev.id == *device_id
                                && (output_id.is_empty() || out.id == *output_id)
                            {
                                out.mix_id = active_mix.clone();
                            } else if out.mix_id == active_mix {
                                out.mix_id.clear();
                            }
                        }
                    }
                    st.main_output = Some(MainOutput {
                        output_device_id: device_id.clone(),
                        output_id: output_id.clone(),
                    });
                }
                WlCommand::SetOutputVolume {
                    device_id,
                    output_id,
                    level,
                } => {
                    if let Some(dev) = st.output_devices.iter_mut().find(|d| d.id == *device_id) {
                        if let Some(out) = dev.outputs.iter_mut().find(|o| o.id == *output_id) {
                            out.level = level.clamp(0.0, 1.0);
                        }
                    }
                }
                WlCommand::SetOutputMute {
                    device_id,
                    output_id,
                    is_muted,
                } => {
                    if let Some(dev) = st.output_devices.iter_mut().find(|d| d.id == *device_id) {
                        if let Some(out) = dev.outputs.iter_mut().find(|o| o.id == *output_id) {
                            out.is_muted = *is_muted;
                        }
                    }
                }
                WlCommand::SetChannelMixVolume {
                    channel_id,
                    mix_id,
                    level,
                } => {
                    if let Some(ch) = st.channels.iter_mut().find(|c| c.id == *channel_id) {
                        if let Some(m) = ch.mixes.iter_mut().find(|m| m.id == *mix_id) {
                            m.level = level.clamp(0.0, 1.0);
                        }
                    }
                }
                WlCommand::SetChannelMixMute {
                    channel_id,
                    mix_id,
                    is_muted,
                } => {
                    if let Some(ch) = st.channels.iter_mut().find(|c| c.id == *channel_id) {
                        if let Some(m) = ch.mixes.iter_mut().find(|m| m.id == *mix_id) {
                            m.is_muted = *is_muted;
                        }
                    }
                }
                WlCommand::Reconnect => {}
            }
        }

        {
            let mut q = self.queue.lock().unwrap();
            enqueue_coalesced(&mut q, cmd);
        }
        unsafe {
            SetEvent(self.cmd_event as HANDLE);
        }
    }

    pub fn stop(self, join_handle: JoinHandle<()>) {
        unsafe {
            SetEvent(self.stop_event as HANDLE);
        }
        let _ = join_handle.join();
        unsafe {
            CloseHandle(self.cmd_event as HANDLE);
            CloseHandle(self.stop_event as HANDLE);
        }
    }
}

pub fn spawn_client(ui_hwnd: HWND) -> (WaveLinkHandle, JoinHandle<()>) {
    let cmd_event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) } as usize;
    let stop_event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) } as usize;
    let state = Arc::new(Mutex::new(WaveLinkState::default()));
    let queue = Arc::new(Mutex::new(VecDeque::new()));

    let handle = WaveLinkHandle {
        state: Arc::clone(&state),
        queue: Arc::clone(&queue),
        cmd_event,
        stop_event,
    };

    let hwnd_usize = ui_hwnd as usize;
    let join = thread::Builder::new()
        .name("wavelink-ws".to_string())
        .spawn(move || {
            worker_loop(hwnd_usize as HWND, state, queue, cmd_event, stop_event);
        })
        .expect("spawn wavelink ws thread");

    (handle, join)
}

fn ws_info_path() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(local)
            .join("Packages")
            .join("Elgato.WaveLink_g54w8ztgkx496")
            .join("LocalState")
            .join("ws-info.json"),
    )
}

fn read_ws_info_port() -> Option<u16> {
    let path = ws_info_path()?;
    let raw = std::fs::read_to_string(path).ok()?;
    let val = serde_json::from_str::<Value>(&raw).ok()?;
    let p = val.get("port").and_then(Value::as_u64)?;
    if (1..=65535).contains(&p) {
        Some(p as u16)
    } else {
        None
    }
}

fn discover_ports(include_fallback: bool) -> Vec<u16> {
    let mut ports = Vec::with_capacity(if include_fallback { 11 } else { 1 });
    if let Some(p) = read_ws_info_port() {
        ports.push(p);
    }
    if include_fallback || ports.is_empty() {
        for p in 1884u16..=1893 {
            if !ports.contains(&p) {
                ports.push(p);
            }
        }
    }
    ports
}

fn connect_wavelink(include_fallback: bool) -> Option<WebSocket<TcpStream>> {
    for port in discover_ports(include_fallback) {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let Ok(stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(250)) else {
            continue;
        };
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(1500)));

        let uri_str = format!("ws://127.0.0.1:{}", port);
        let Ok(uri) = uri_str.parse::<Uri>() else {
            continue;
        };
        let req = ClientRequestBuilder::new(uri).with_header("Origin", "streamdeck://");
        match client(req, stream) {
            Ok((ws, _)) => return Some(ws),
            Err(_) => continue,
        }
    }
    None
}

enum PendingKind {
    AppInfo,
    OutputDevices,
    Mixes,
    Channels,
    MainOutput,
}

fn send_rpc(
    ws: &mut WebSocket<TcpStream>,
    next_id: &mut u64,
    pending: &mut HashMap<u64, PendingKind>,
    kind: Option<PendingKind>,
    method: &str,
    params: Option<Value>,
) -> bool {
    let id = *next_id;
    *next_id += 1;
    let payload = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params.unwrap_or(Value::Null),
    });
    if let Some(k) = kind {
        if pending.len() > 64 {
            pending.clear();
        }
        pending.insert(id, k);
    }
    ws.send(Message::Text(payload.to_string().into())).is_ok()
}

fn notify_ui(hwnd: HWND) {
    unsafe {
        let _ = PostMessageW(hwnd, WM_APP_STATE_UPDATED, 0, 0);
    }
}

fn worker_loop(
    ui_hwnd: HWND,
    state: Arc<Mutex<WaveLinkState>>,
    queue: Arc<Mutex<VecDeque<WlCommand>>>,
    cmd_event: usize,
    stop_event: usize,
) {
    let mut retry_count: u32 = 0;
    loop {
        if unsafe { WaitForSingleObject(stop_event as HANDLE, 0) } == WAIT_OBJECT_0 {
            break;
        }

        let include_fallback = retry_count % 4 == 3;
        let Some(mut ws) = connect_wavelink(include_fallback) else {
            {
                let mut st = state.lock().unwrap();
                if st.connected {
                    st.connected = false;
                    drop(st);
                    notify_ui(ui_hwnd);
                }
            }
            // Discard stale queued mutations while disconnected
            queue.lock().unwrap().clear();

            let delay_ms = match retry_count {
                0 => 3000,
                1 => 5000,
                _ => 10000,
            };
            retry_count = retry_count.saturating_add(1);

            let handles = [stop_event as HANDLE, cmd_event as HANDLE];
            let wait = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, delay_ms) };
            if wait == WAIT_OBJECT_0 {
                break;
            }
            if wait == WAIT_OBJECT_0 + 1 {
                retry_count = 0;
            }
            continue;
        };
        retry_count = 0;

        let _ = ws.get_ref().set_read_timeout(None);
        let _ = ws.get_ref().set_nonblocking(true);

        let sock_event = unsafe { WSACreateEvent() };
        let raw_sock = ws.get_ref().as_raw_socket() as SOCKET;
        unsafe {
            WSAEventSelect(raw_sock, sock_event, (FD_READ | FD_CLOSE) as i32);
        }

        let mut next_id = 1u64;
        let mut pending: HashMap<u64, PendingKind> = HashMap::new();

        let ok = send_rpc(
            &mut ws,
            &mut next_id,
            &mut pending,
            Some(PendingKind::AppInfo),
            "getApplicationInfo",
            None,
        ) && send_rpc(
            &mut ws,
            &mut next_id,
            &mut pending,
            Some(PendingKind::OutputDevices),
            "getOutputDevices",
            None,
        ) && send_rpc(
            &mut ws,
            &mut next_id,
            &mut pending,
            Some(PendingKind::Mixes),
            "getMixes",
            None,
        ) && send_rpc(
            &mut ws,
            &mut next_id,
            &mut pending,
            Some(PendingKind::Channels),
            "getChannels",
            None,
        );

        if ok {
            state.lock().unwrap().connected = true;
            notify_ui(ui_hwnd);
        }

        let mut reconnect_requested = !ok;
        while !reconnect_requested {
            // 1. Drain outbound command queue
            let mut cmds = {
                let mut q = queue.lock().unwrap();
                q.drain(..).collect::<Vec<_>>()
            };
            for cmd in cmds.drain(..) {
                let sent = match cmd {
                    WlCommand::SwitchOutput {
                        device_id,
                        output_id,
                    } => {
                        let out_id = if output_id.is_empty() {
                            device_id.clone()
                        } else {
                            output_id
                        };
                        send_rpc(
                            &mut ws,
                            &mut next_id,
                            &mut pending,
                            Some(PendingKind::MainOutput),
                            "setOutputDevice",
                            Some(json!({
                                "mainOutput": {
                                    "outputDeviceId": device_id,
                                    "outputId": out_id,
                                }
                            })),
                        )
                    }
                    WlCommand::SetOutputVolume {
                        device_id,
                        output_id,
                        level,
                    } => send_rpc(
                        &mut ws,
                        &mut next_id,
                        &mut pending,
                        None,
                        "setOutputDevice",
                        Some(json!({
                            "outputDevice": {
                                "id": device_id,
                                "outputs": [{
                                    "id": output_id,
                                    "level": level.clamp(0.0, 1.0),
                                }]
                            }
                        })),
                    ),
                    WlCommand::SetOutputMute {
                        device_id,
                        output_id,
                        is_muted,
                    } => send_rpc(
                        &mut ws,
                        &mut next_id,
                        &mut pending,
                        None,
                        "setOutputDevice",
                        Some(json!({
                            "outputDevice": {
                                "id": device_id,
                                "outputs": [{
                                    "id": output_id,
                                    "isMuted": is_muted,
                                }]
                            }
                        })),
                    ),
                    WlCommand::SetChannelMixVolume {
                        channel_id,
                        mix_id,
                        level,
                    } => send_rpc(
                        &mut ws,
                        &mut next_id,
                        &mut pending,
                        None,
                        "setChannel",
                        Some(json!({
                            "id": channel_id,
                            "mixes": [{
                                "id": mix_id,
                                "level": level.clamp(0.0, 1.0),
                            }]
                        })),
                    ),
                    WlCommand::SetChannelMixMute {
                        channel_id,
                        mix_id,
                        is_muted,
                    } => send_rpc(
                        &mut ws,
                        &mut next_id,
                        &mut pending,
                        None,
                        "setChannel",
                        Some(json!({
                            "id": channel_id,
                            "mixes": [{
                                "id": mix_id,
                                "isMuted": is_muted,
                            }]
                        })),
                    ),
                    WlCommand::Reconnect => {
                        reconnect_requested = true;
                        true
                    }
                };
                if !sent {
                    reconnect_requested = true;
                    break;
                }
            }
            if reconnect_requested {
                break;
            }

            // 2. Drain all available inbound messages until WouldBlock
            let mut changed = false;
            let mut need_refresh_outputs = false;
            let mut need_refresh_channels = false;
            let mut need_flush = false;

            loop {
                match ws.read() {
                    Ok(Message::Text(text)) => {
                        let outcome = handle_json_frame(&text, &mut pending, &state);
                        changed |= outcome.changed;
                        need_refresh_outputs |= outcome.need_refresh_outputs;
                        need_refresh_channels |= outcome.need_refresh_channels;
                    }
                    Ok(Message::Ping(_)) => {
                        need_flush = true;
                    }
                    Ok(Message::Close(_)) => {
                        reconnect_requested = true;
                        break;
                    }
                    Ok(_) => {}
                    Err(WsError::Io(ref e))
                        if e.kind() == ErrorKind::WouldBlock
                            || e.kind() == ErrorKind::Interrupted =>
                    {
                        break;
                    }
                    Err(_) => {
                        reconnect_requested = true;
                        break;
                    }
                }
            }

            if need_flush && !reconnect_requested {
                let _ = ws.flush();
            }
            if need_refresh_outputs && !reconnect_requested {
                let _ = send_rpc(
                    &mut ws,
                    &mut next_id,
                    &mut pending,
                    Some(PendingKind::OutputDevices),
                    "getOutputDevices",
                    None,
                );
            }
            if need_refresh_channels && !reconnect_requested {
                let _ = send_rpc(
                    &mut ws,
                    &mut next_id,
                    &mut pending,
                    Some(PendingKind::Channels),
                    "getChannels",
                    None,
                );
            }
            if changed {
                notify_ui(ui_hwnd);
            }
            if reconnect_requested {
                break;
            }

            // 3. Sleep efficiently with 0% CPU until stop, command, or socket event
            let handles = [
                stop_event as HANDLE,
                cmd_event as HANDLE,
                sock_event as HANDLE,
            ];
            let wait = unsafe { WaitForMultipleObjects(3, handles.as_ptr(), 0, INFINITE) };
            if wait == WAIT_OBJECT_0 {
                unsafe {
                    let _ = ws.close(None);
                    WSACloseEvent(sock_event);
                }
                return;
            }
            if wait == WAIT_OBJECT_0 + 2 {
                let mut net_events: WSANETWORKEVENTS = unsafe { std::mem::zeroed() };
                unsafe {
                    WSAEnumNetworkEvents(raw_sock, sock_event, &mut net_events);
                }
                if (net_events.lNetworkEvents & FD_CLOSE as i32) != 0 {
                    // Drain any final bytes before closing
                    while let Ok(Message::Text(text)) = ws.read() {
                        let outcome = handle_json_frame(&text, &mut pending, &state);
                        if outcome.changed {
                            notify_ui(ui_hwnd);
                        }
                    }
                    reconnect_requested = true;
                }
            }
        }

        unsafe {
            WSAEventSelect(raw_sock, 0, 0);
            WSACloseEvent(sock_event);
        }

        {
            let mut st = state.lock().unwrap();
            st.connected = false;
        }
        notify_ui(ui_hwnd);

        let wait = unsafe { WaitForSingleObject(stop_event as HANDLE, 1500) };
        if wait != WAIT_TIMEOUT {
            break;
        }
    }
}

struct FrameOutcome {
    changed: bool,
    need_refresh_outputs: bool,
    need_refresh_channels: bool,
}

fn handle_json_frame(
    text: &str,
    pending: &mut HashMap<u64, PendingKind>,
    state: &Arc<Mutex<WaveLinkState>>,
) -> FrameOutcome {
    let mut outcome = FrameOutcome {
        changed: false,
        need_refresh_outputs: false,
        need_refresh_channels: false,
    };

    let Ok(mut val) = serde_json::from_str::<Value>(text) else {
        return outcome;
    };

    if let Some(id) = val.get("id").and_then(Value::as_u64) {
        let Some(kind) = pending.remove(&id) else {
            return outcome;
        };
        let Some(mut result) = val.get_mut("result").map(Value::take) else {
            return outcome;
        };

        let mut st = state.lock().unwrap();
        match kind {
            PendingKind::AppInfo => {
                if let Some(ver) = result.get("version").and_then(Value::as_str) {
                    st.app_version = ver.to_string();
                }
                outcome.changed = true;
            }
            PendingKind::OutputDevices => {
                if let Ok(parsed) = serde_json::from_value::<OutputDevicesPayload>(result) {
                    st.apply_output_devices(parsed.output_devices, parsed.main_output);
                    outcome.changed = true;
                }
            }
            PendingKind::Mixes => {
                if let Ok(parsed) = serde_json::from_value::<MixesPayload>(result) {
                    st.mixes = parsed.mixes;
                    outcome.changed = true;
                }
            }
            PendingKind::Channels => {
                if let Ok(parsed) = serde_json::from_value::<ChannelsPayload>(result) {
                    st.channels = parsed.channels;
                    outcome.changed = true;
                }
            }
            PendingKind::MainOutput => {
                if let Some(main_val) = result.get_mut("mainOutput").map(Value::take) {
                    if let Ok(main) = serde_json::from_value::<MainOutput>(main_val) {
                        st.main_output = Some(main);
                        outcome.changed = true;
                    }
                }
            }
        }
        return outcome;
    }

    // Server -> client notification
    let Some(method) = val
        .get("method")
        .and_then(Value::as_str)
        .map(str::to_string)
    else {
        return outcome;
    };
    let Some(params) = val.get_mut("params").map(Value::take) else {
        return outcome;
    };

    let mut st = state.lock().unwrap();
    match method.as_str() {
        "outputDevicesChanged" => {
            if let Ok(parsed) = serde_json::from_value::<OutputDevicesPayload>(params) {
                st.apply_output_devices(parsed.output_devices, parsed.main_output);
                outcome.changed = true;
            }
        }
        "outputDeviceChanged" => {
            if st.apply_partial_output_device(&params) {
                outcome.changed = true;
            } else {
                outcome.need_refresh_outputs = true;
            }
        }
        "channelsChanged" => {
            if let Ok(parsed) = serde_json::from_value::<ChannelsPayload>(params) {
                st.channels = parsed.channels;
                outcome.changed = true;
            }
        }
        "channelChanged" => {
            if st.apply_partial_channel(&params) {
                outcome.changed = true;
            } else {
                outcome.need_refresh_channels = true;
            }
        }
        "mixesChanged" => {
            if let Ok(parsed) = serde_json::from_value::<MixesPayload>(params) {
                st.mixes = parsed.mixes;
                outcome.changed = true;
            }
        }
        "mixChanged" => {
            if st.apply_partial_mix(&params) {
                outcome.changed = true;
            }
        }
        _ => {}
    }

    outcome
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OutputDevicesPayload {
    main_output: Option<MainOutput>,
    output_devices: Vec<OutputDevice>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MixesPayload {
    mixes: Vec<Mix>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChannelsPayload {
    channels: Vec<Channel>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_live_wavelink_3_5_payloads_and_merges_updates() {
        let out_json = r#"{
            "mainOutput": {
                "outputDeviceId": "{0.0.0.00000000}.{097d5dad-30c6-4e37-8c49-bc3198e82fce}",
                "outputId": "{0.0.0.00000000}.{097d5dad-30c6-4e37-8c49-bc3198e82fce}"
            },
            "outputDevices": [
                {
                    "id": "{0.0.0.00000000}.{34231ce4-afbc-4e55-8ce9-faf7696833c3}",
                    "name": "Elgato Wave XLR MK.2",
                    "deviceType": "commonWave",
                    "outputs": [
                        { "id": "{0.0.0.00000000}.{34231ce4-afbc-4e55-8ce9-faf7696833c3}", "name": "Elgato Wave XLR MK.2", "isMuted": false, "level": 0.23, "mixId": "" }
                    ]
                },
                {
                    "id": "{0.0.0.00000000}.{097d5dad-30c6-4e37-8c49-bc3198e82fce}",
                    "name": "Realtek Digital Output (Realtek(R) Audio)",
                    "deviceType": "thirdParty",
                    "outputs": [
                        { "id": "{0.0.0.00000000}.{097d5dad-30c6-4e37-8c49-bc3198e82fce}", "name": "Realtek Digital Output (Realtek(R) Audio)", "isMuted": false, "level": 0.6, "mixId": "PCM_IN_01_V_00_SD1" }
                    ]
                }
            ]
        }"#;

        let ch_json = r#"{
            "channels": [
                {
                    "id": "PCM_OUT_00_V_02_SD2",
                    "name": "Game",
                    "type": "Software",
                    "level": 1,
                    "isMuted": false,
                    "mixes": [
                        { "id": "PCM_IN_01_V_00_SD1", "level": 0.6471, "isMuted": false },
                        { "id": "PCM_IN_01_V_02_SD2", "level": 0.72, "isMuted": false }
                    ]
                }
            ]
        }"#;

        let out_parsed: OutputDevicesPayload = serde_json::from_str(out_json).unwrap();
        let ch_parsed: ChannelsPayload = serde_json::from_str(ch_json).unwrap();

        let mut state = WaveLinkState {
            connected: true,
            ..Default::default()
        };
        state.apply_output_devices(out_parsed.output_devices, out_parsed.main_output);
        state.channels = ch_parsed.channels;

        let (dev, out) = state.active_output().unwrap();
        assert_eq!(dev.name, "Realtek Digital Output (Realtek(R) Audio)");
        assert!((out.level - 0.6).abs() < 1e-5);

        let partial_out: Value = serde_json::from_str(
            r#"{"id":"{0.0.0.00000000}.{097d5dad-30c6-4e37-8c49-bc3198e82fce}","outputs":[{"id":"{0.0.0.00000000}.{097d5dad-30c6-4e37-8c49-bc3198e82fce}","level":0.48,"isMuted":true}]}"#,
        )
        .unwrap();
        assert!(state.apply_partial_output_device(&partial_out));
        let (_, out2) = state.active_output().unwrap();
        assert!((out2.level - 0.48).abs() < 1e-5);
        assert!(out2.is_muted);

        let partial_ch: Value = serde_json::from_str(
            r#"{"id":"PCM_OUT_00_V_02_SD2","mixes":[{"id":"PCM_IN_01_V_00_SD1","level":0.5}]}"#,
        )
        .unwrap();
        assert!(state.apply_partial_channel(&partial_ch));
        assert!((state.channels[0].mixes[0].level - 0.5).abs() < 1e-5);
        assert!((state.channels[0].mixes[1].level - 0.72).abs() < 1e-5);
    }

    #[test]
    fn coalesces_rapid_volume_updates() {
        let mut q = VecDeque::new();
        enqueue_coalesced(
            &mut q,
            WlCommand::SetOutputVolume {
                device_id: "d1".into(),
                output_id: "o1".into(),
                level: 0.2,
            },
        );
        enqueue_coalesced(
            &mut q,
            WlCommand::SetOutputVolume {
                device_id: "d1".into(),
                output_id: "o1".into(),
                level: 0.5,
            },
        );
        enqueue_coalesced(
            &mut q,
            WlCommand::SetChannelMixVolume {
                channel_id: "c1".into(),
                mix_id: "m1".into(),
                level: 0.3,
            },
        );
        enqueue_coalesced(
            &mut q,
            WlCommand::SetChannelMixVolume {
                channel_id: "c1".into(),
                mix_id: "m1".into(),
                level: 0.8,
            },
        );
        assert_eq!(q.len(), 2);
        match &q[0] {
            WlCommand::SetOutputVolume { level, .. } => assert!((*level - 0.5).abs() < 1e-5),
            _ => panic!("expected output volume"),
        }
        match &q[1] {
            WlCommand::SetChannelMixVolume { level, .. } => assert!((*level - 0.8).abs() < 1e-5),
            _ => panic!("expected channel mix volume"),
        }
    }
}
