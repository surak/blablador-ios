//! Blablador on the Xbox.
//!
//! A retail Xbox runs only UWP apps, and neither winit nor eframe does UWP, so this is the smallest host that
//! can draw egui there: a `CoreApplication` with one `CoreWindow`, a Direct3D 11 swap chain made for that
//! window, and `egui-directx11` painting into it. The controller works the way UWP apps get it by default on
//! the console: as a pointer (mouse mode), so pointer events are all the input egui needs; text comes from the
//! system keyboard, which the console shows over a focused text field when `InputPane` is asked.

#![windows_subsystem = "windows"]

mod chat;

use chat::Chat;
use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use windows::core::{implement, Interface, Result, HSTRING};
use windows::ApplicationModel::Core::{CoreApplication, CoreApplicationView, IFrameworkView, IFrameworkViewSource, IFrameworkViewSource_Impl, IFrameworkView_Impl};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Display::DisplayInformation;
use windows::UI::Core::{CharacterReceivedEventArgs, CoreProcessEventsOption, CoreWindow, KeyEventArgs, PointerEventArgs};
use windows::UI::ViewManagement::{ApplicationView, ApplicationViewBoundsMode, InputPane};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows_core::{IUnknown, Ref};

fn main() -> Result<()> {
    let source: IFrameworkViewSource = Source.into();
    CoreApplication::Run(&source)
}

#[implement(IFrameworkViewSource)]
struct Source;

impl IFrameworkViewSource_Impl for Source_Impl {
    fn CreateView(&self) -> Result<IFrameworkView> {
        Ok(View { window: RefCell::new(None) }.into())
    }
}

#[implement(IFrameworkView)]
struct View {
    window: RefCell<Option<CoreWindow>>,
}

impl IFrameworkView_Impl for View_Impl {
    fn Initialize(&self, _view: Ref<CoreApplicationView>) -> Result<()> {
        Ok(())
    }
    fn SetWindow(&self, window: Ref<CoreWindow>) -> Result<()> {
        *self.window.borrow_mut() = window.as_ref().cloned();
        Ok(())
    }
    fn Load(&self, _entry: &HSTRING) -> Result<()> {
        Ok(())
    }
    fn Run(&self) -> Result<()> {
        let window = self.window.borrow().clone().expect("SetWindow comes before Run");
        run(window)
    }
    fn Uninitialize(&self) -> Result<()> {
        Ok(())
    }
}

/// Input gathered by the window's event handlers between two frames.
#[derive(Default)]
struct Input {
    events: Vec<egui::Event>,
    pointer: Option<egui::Pos2>,
}

fn pointer_pos(args: &PointerEventArgs) -> Option<egui::Pos2> {
    let p = args.CurrentPoint().ok()?.Position().ok()?;
    Some(egui::pos2(p.X, p.Y))
}

fn key(code: i32) -> Option<egui::Key> {
    // Windows.System.VirtualKey values.
    Some(match code {
        8 => egui::Key::Backspace,
        9 => egui::Key::Tab,
        13 => egui::Key::Enter,
        27 => egui::Key::Escape,
        37 => egui::Key::ArrowLeft,
        38 => egui::Key::ArrowUp,
        39 => egui::Key::ArrowRight,
        40 => egui::Key::ArrowDown,
        46 => egui::Key::Delete,
        36 => egui::Key::Home,
        35 => egui::Key::End,
        // The controller's B is Escape-like ("GamepadB"), A presses the focused button ("GamepadA").
        196 => egui::Key::Escape,
        195 => egui::Key::Enter,
        _ => return None,
    })
}

fn listen(window: &CoreWindow, input: &Arc<Mutex<Input>>) -> Result<()> {
    let i = input.clone();
    window.PointerMoved(&TypedEventHandler::new(move |_, args: Ref<PointerEventArgs>| {
        if let Some(pos) = args.as_ref().and_then(pointer_pos) {
            let mut i = i.lock().unwrap();
            i.pointer = Some(pos);
            i.events.push(egui::Event::PointerMoved(pos));
        }
        Ok(())
    }))?;
    for pressed in [true, false] {
        let i = input.clone();
        let handler = TypedEventHandler::new(move |_, args: Ref<PointerEventArgs>| {
            if let Some(pos) = args.as_ref().and_then(pointer_pos) {
                i.lock().unwrap().events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
            }
            Ok(())
        });
        if pressed {
            window.PointerPressed(&handler)?;
        } else {
            window.PointerReleased(&handler)?;
        }
    }
    let i = input.clone();
    window.PointerWheelChanged(&TypedEventHandler::new(move |_, args: Ref<PointerEventArgs>| {
        if let Some(delta) = args.as_ref().and_then(|a| a.CurrentPoint().ok()?.Properties().ok()?.MouseWheelDelta().ok()) {
            i.lock().unwrap().events.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, delta as f32 / 2.0), modifiers: Default::default(), phase: egui::TouchPhase::Move });
        }
        Ok(())
    }))?;
    let i = input.clone();
    window.CharacterReceived(&TypedEventHandler::new(move |_, args: Ref<CharacterReceivedEventArgs>| {
        if let Some(c) = args.as_ref().and_then(|a| a.KeyCode().ok()).and_then(char::from_u32) {
            if !c.is_control() {
                i.lock().unwrap().events.push(egui::Event::Text(c.to_string()));
            }
        }
        Ok(())
    }))?;
    let i = input.clone();
    window.KeyDown(&TypedEventHandler::new(move |_, args: Ref<KeyEventArgs>| {
        if let Some(k) = args.as_ref().and_then(|a| a.VirtualKey().ok()).and_then(|v| key(v.0)) {
            i.lock().unwrap().events.push(egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
        }
        Ok(())
    }))?;
    Ok(())
}

struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    target: Option<ID3D11RenderTargetView>,
    size: (u32, u32),
}

impl Gpu {
    fn new(window: &CoreWindow, size: (u32, u32)) -> Result<Gpu> {
        let mut device = None;
        let mut context = None;
        unsafe {
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
        }
        let device: ID3D11Device = device.expect("device");
        let context = context.expect("context");
        let factory: IDXGIFactory2 = unsafe { device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()? };
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0,
            Height: size.1,
            // egui blends in gamma space: a plain UNORM target, not _SRGB.
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            Scaling: DXGI_SCALING_STRETCH,
            ..Default::default()
        };
        let swap_chain = unsafe { factory.CreateSwapChainForCoreWindow(&device, &window.cast::<IUnknown>()?, &desc, None)? };
        let mut gpu = Gpu { device, context, swap_chain, target: None, size };
        gpu.make_target()?;
        Ok(gpu)
    }

    fn make_target(&mut self) -> Result<()> {
        let buffer: ID3D11Texture2D = unsafe { self.swap_chain.GetBuffer(0)? };
        let mut target = None;
        unsafe { self.device.CreateRenderTargetView(&buffer, None, Some(&mut target))? };
        self.target = target;
        Ok(())
    }

    fn resize(&mut self, size: (u32, u32)) -> Result<()> {
        if size == self.size || size.0 == 0 || size.1 == 0 {
            return Ok(());
        }
        self.target = None;
        unsafe { self.swap_chain.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))? };
        self.size = size;
        self.make_target()
    }
}

fn run(window: CoreWindow) -> Result<()> {
    // The whole TV: the app draws to the edges and keeps its own margin for overscan.
    if let Ok(view) = ApplicationView::GetForCurrentView() {
        let _ = view.SetDesiredBoundsMode(ApplicationViewBoundsMode::UseCoreWindow);
    }
    let input = Arc::new(Mutex::new(Input::default()));
    listen(&window, &input)?;
    window.Activate()?;

    let scale = || DisplayInformation::GetForCurrentView().and_then(|d| d.RawPixelsPerViewPixel()).unwrap_or(1.0) as f32;
    let bounds = || window.Bounds().map(|b| egui::vec2(b.Width, b.Height)).unwrap_or(egui::vec2(1280.0, 720.0));
    let physical = |s: f32| {
        let b = bounds();
        ((b.x * s).round().max(1.0) as u32, (b.y * s).round().max(1.0) as u32)
    };

    let mut gpu = Gpu::new(&window, physical(scale()))?;
    let mut renderer = egui_directx11::Renderer::new(&gpu.device)?;
    let ctx = egui::Context::default();
    ctx.set_visuals(egui::Visuals::dark());
    // Read from across the room: bigger than on a desk.
    ctx.set_zoom_factor(1.5);
    let mut chat = Chat::load();
    let dispatcher = window.Dispatcher()?;
    let mut keyboard_shown = false;

    loop {
        dispatcher.ProcessEvents(CoreProcessEventsOption::ProcessAllIfPresent)?;
        if window.Visible().map(|v| !v).unwrap_or(false) {
            dispatcher.ProcessEvents(CoreProcessEventsOption::ProcessOneAndAllPending)?;
            continue;
        }
        let s = scale();
        gpu.resize(physical(s))?;
        let events = std::mem::take(&mut input.lock().unwrap().events);
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, bounds())),
            events,
            ..Default::default()
        };
        ctx.set_pixels_per_point(s * ctx.zoom_factor());
        let output = ctx.run_ui(raw, |ui| chat.ui(ui));
        // The console's keyboard comes up over a text field that has the focus, and goes when it loses it.
        let wants_keyboard = output.platform_output.ime.is_some();
        if wants_keyboard != keyboard_shown {
            if let Ok(pane) = InputPane::GetForCurrentView() {
                let _ = if wants_keyboard { pane.TryShow() } else { pane.TryHide() };
            }
            keyboard_shown = wants_keyboard;
        }
        let (render_output, _, _) = egui_directx11::split_output(output);
        if let Some(target) = &gpu.target {
            unsafe { gpu.context.ClearRenderTargetView(target, &[0.07, 0.07, 0.09, 1.0]) };
            renderer.render(&gpu.context, target, &ctx, render_output)?;
        }
        unsafe { gpu.swap_chain.Present(1, DXGI_PRESENT(0)).ok()? };
    }
}
