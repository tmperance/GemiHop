<p align="center">
  <img src="assets/icon_source.png" width="84" alt="GemiHop icon" />
</p>

# GemiHop

Ultra-lightweight Windows 11 system tray Audio Switcher & Mixer for Elgato Wave Link 3.x — made with Gemini.

## Features

- **Pure Native Rust + Win32 GDI**: ~550 KB standalone release binary, ~0% idle CPU, ~1–2 MB RAM, with zero WebView/Electron/runtime dependencies.
- **2-Step Safe Output Switching**: The first left-click on the tray icon opens the non-activating device switcher list without accidentally switching; subsequent left-clicks cycle outputs, or click any device row directly.
- **Hover Scroll Volume Control**: Hover over the tray icon or device list popup and scroll to adjust master output volume (uses a hover-only `WH_MOUSE_LL` hook that disarms immediately when the cursor leaves).
- **Unified Dark-Mode Flyout Mixer**: Right-click the tray icon to manage output devices (right-click a row to hide), master volume/mute, per-channel mix tabs (`Personal Mix` / `Stream Mix` / `Chat Mix`), plus quick `Open Wave Link`, refresh, close, and quit buttons.
- **Inline Settings**: Click the gear icon to configure wheel step (`2%` / `4%` / `5%` or direct `1–25%` input), device list popup timeout (`1s` / `3s` / `5s` or direct `1–30s` input), language (`Auto` / `한국어` / `English`), optional global hotkeys, Windows autostart, and hidden-device restore.
- **Automatic Wave Link Discovery**: Reads Wave Link 3.x's local `ws-info.json` for WebSocket port discovery with event-driven I/O (`WSAEventSelect`) and automatic reconnect backoff.

## Controls

| Action | Behavior |
| --- | --- |
| **Tray Left-Click (1st)** | Open output device switcher popup (no accidental switch) |
| **Tray Left-Click (2nd+)** | Cycle to the next visible output device |
| **Popup Device Row Click** | Switch directly to that output device |
| **Mouse Wheel (Tray / Popup)** | Adjust active output volume by configured step |
| **Tray Middle-Click** | Toggle mute on the active output |
| **Tray Right-Click** | Toggle the Flyout mixer & settings window (also closes via `×`) |
| **Global Hotkeys (Optional)** | `Ctrl+Alt+PgUp` / `PgDn` (Volume), `Ctrl+Alt+End` (Mute), `Ctrl+Alt+Home` (Cycle output) |

## Requirements

- Windows 11 (x64)
- Elgato Wave Link 3.x installed and running (`%LOCALAPPDATA%\Packages\Elgato.WaveLink_g54w8ztgkx496\LocalState\ws-info.json`)

## Build from Source

### Prerequisites

- Rust toolchain (`rust-toolchain.toml` pins `stable-x86_64-pc-windows-msvc`)
- Visual Studio Build Tools with C++ workload and Windows SDK (`rc.exe`)

### Build Commands

Open an x64 Native Tools / MSVC environment (or initialize `vcvars64.bat`) and run:

```cmd
call "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
cargo test
cargo build --release
```

The compiled executable is written to `target\release\gemihop.exe`.

### Optional: Regenerate Icons

```cmd
pip install pillow
python scripts/build_icons.py assets/icon_source.png
```

## Configuration & Storage

- **Settings file**: `%APPDATA%\GemiHop\config.json`
- **Autostart registry value** (when enabled): `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\GemiHop`

## License

Released under the [MIT License](LICENSE).

---

## 한국어 요약 (Korean Overview)

**GemiHop**은 Elgato Wave Link 3.x를 위한 초경량 Windows 11 시스템 트레이 오디오 스위처 & 믹서입니다 (Rust + Win32 GDI 기반, 단일 exe ~550 KB, 유휴 CPU ~0%).

- **안전한 2단계 출력 전환**: 트레이 아이콘 1회 좌클릭으로 출력 장치 목록을 먼저 열고, 추가 좌클릭 또는 목록의 장치 이름 클릭으로 출력을 전환합니다.
- **트레이 휠 볼륨 조절**: 트레이 아이콘이나 목록창 위에 마우스를 올린 상태에서 휠 스크롤로 마스터 출력 볼륨을 바로 조절할 수 있습니다 (커서가 벗어나면 훅 자동 해제).
- **통합 믹서 & 인라인 설정**: 트레이 아이콘 우클릭으로 출력 장치 관리(우클릭 숨김), 마스터 볼륨·음소거, 채널별 믹스(`Personal` / `Stream` / `Chat`)를 제어할 수 있습니다. 상단 톱니바퀴(⚙)에서 휠 단위(`1–25%`), 목록창 유지 시간(`1–30초`), 언어(`자동` / `한국어` / `English`), 전역 단축키, Windows 시작 시 자동 실행을 설정할 수 있습니다.
- **빌드 방법**: MSVC(`vcvars64.bat`) 환경에서 `cargo test` 및 `cargo build --release`를 실행하면 `target\release\gemihop.exe`가 생성됩니다.
