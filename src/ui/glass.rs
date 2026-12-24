use super::draw::Canvas;
use super::panel::{PAD, RADIUS};
use crate::settings::{self, Appearance};
use std::cell::OnceCell;
use windows::{
    core::{Interface, Result},
    Foundation::Size,
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    System::DispatcherQueueController,
    Win32::{
        Foundation::{HMODULE, HWND, POINT},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH},
            Dxgi::IDXGISurface,
        },
        System::WinRT::{
            Composition::{
                ICompositionDrawingSurfaceInterop, ICompositorDesktopInterop, ICompositorInterop,
            },
            CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_STA,
            DQTYPE_THREAD_CURRENT,
        },
    },
    UI::Composition::{CompositionGraphicsDevice, Compositor, Desktop::DesktopWindowTarget},
};
use windows_numerics::{Vector2, Vector3};
use windows_sys::Win32::Foundation::{HWND as Window, POINT as Position};

// Both Sona windows live on the same thread. Ordinary mode has no GPU resources.
#[derive(Default)]
pub struct Glass {
    layers: Vec<Layer>,
    device: OnceCell<Option<Device>>,
    queue: OnceCell<Option<DispatcherQueueController>>,
}

impl Glass {
    pub fn clear(&mut self) {
        self.layers.clear();
        self.device.take();
    }

    pub fn present(
        &mut self,
        window: Window,
        canvas: &Canvas,
        position: Position,
        scale: f32,
        theme: Appearance,
    ) {
        // Keep the layered window's alpha hit mask and the regular GDI fallback.
        canvas.present(window, position);
        if !theme.glass {
            return;
        }

        let Some(device) = self.device.get_or_init(|| {
            if !settings::transparency_enabled() {
                return None;
            }
            self.queue
                .get_or_init(|| unsafe {
                    CreateDispatcherQueueController(DispatcherQueueOptions {
                        dwSize: size_of::<DispatcherQueueOptions>() as u32,
                        threadType: DQTYPE_THREAD_CURRENT,
                        apartmentType: DQTAT_COM_STA,
                    })
                    .ok()
                })
                .as_ref()?;
            Device::new().ok()
        }) else {
            return;
        };

        if device
            .draw(&mut self.layers, HWND(window), canvas, scale)
            .is_err()
        {
            // Drop stale visuals on device loss. Retry when glass is next enabled.
            self.clear();
            let _ = self.device.set(None);
        }
    }
}

struct Device {
    c: Compositor,
    graphics: CompositionGraphicsDevice,
    context: ID3D11DeviceContext,
}

impl Device {
    fn new() -> Result<Self> {
        let c = Compositor::new()?;
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let graphics = c
                .cast::<ICompositorInterop>()?
                .CreateGraphicsDevice(&device.unwrap())?;
            Ok(Self {
                c,
                graphics,
                context: context.unwrap(),
            })
        }
    }

    fn draw(
        &self,
        layers: &mut Vec<Layer>,
        window: HWND,
        canvas: &Canvas,
        scale: f32,
    ) -> Result<()> {
        let layer = match layers.iter_mut().find(|l| l.window == window) {
            Some(layer) => layer,
            None => {
                layers.push(Layer::new(self, window)?);
                layers.last_mut().unwrap()
            }
        };
        let size = (canvas.size.cx, canvas.size.cy);
        if layer.size != size {
            layer.resize(self, size.0, size.1, scale)?;
        }
        self.upload(layer.surface.as_ref().unwrap(), canvas)
    }

    // Only the app's own premultiplied BGRA pixels are uploaded. Windows supplies
    // the live, blurred background directly to the clipped visual below them.
    fn upload(&self, surface: &ICompositionDrawingSurfaceInterop, canvas: &Canvas) -> Result<()> {
        let mut offset = POINT::default();
        unsafe {
            let dx: IDXGISurface = surface.BeginDraw(None, &mut offset)?;
            let result = dx.cast::<ID3D11Texture2D>().map(|texture| {
                let rect = D3D11_BOX {
                    left: offset.x as u32,
                    top: offset.y as u32,
                    front: 0,
                    right: (offset.x + canvas.size.cx) as u32,
                    bottom: (offset.y + canvas.size.cy) as u32,
                    back: 1,
                };
                self.context.UpdateSubresource(
                    &texture,
                    0,
                    Some(&rect),
                    canvas.data(),
                    canvas.size.cx as u32 * 4,
                    0,
                );
            });
            surface.EndDraw()?;
            result
        }
    }
}

struct Layer {
    window: HWND,
    target: DesktopWindowTarget,
    size: (i32, i32),
    surface: Option<ICompositionDrawingSurfaceInterop>,
}
impl Layer {
    fn new(device: &Device, window: HWND) -> Result<Self> {
        let target = unsafe {
            let target = device
                .c
                .cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(window, false)?;
            let yes = 1i32;
            DwmSetWindowAttribute(
                window,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                (&raw const yes).cast(),
                4,
            )?;
            target
        };
        Ok(Self {
            window,
            target,
            size: (0, 0),
            surface: None,
        })
    }
    fn resize(&mut self, device: &Device, w: i32, h: i32, scale: f32) -> Result<()> {
        let c = &device.c;
        let width = w as f32;
        let height = h as f32;
        let size = Vector2 {
            X: width,
            Y: height,
        };
        let pad = PAD as f32 * scale;
        let inside = Vector2 {
            X: width - pad * 2.0,
            Y: height - pad * 2.0,
        };
        let radius = RADIUS * scale;
        let shape = c.CreateRoundedRectangleGeometry()?;
        shape.SetSize(inside)?;
        shape.SetCornerRadius(Vector2 {
            X: radius,
            Y: radius,
        })?;
        let pane = c.CreateSpriteVisual()?;
        pane.SetOffset(Vector3 {
            X: pad,
            Y: pad,
            Z: 0.0,
        })?;
        pane.SetSize(inside)?;
        pane.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        pane.SetBrush(&c.CreateHostBackdropBrush()?)?;

        let bitmap = device.graphics.CreateDrawingSurface(
            Size {
                Width: width,
                Height: height,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let content = c.CreateSpriteVisual()?;
        content.SetSize(size)?;
        content.SetBrush(&c.CreateSurfaceBrushWithSurface(&bitmap)?)?;

        let root = c.CreateContainerVisual()?;
        root.SetSize(size)?;
        root.Children()?.InsertAtBottom(&pane)?;
        root.Children()?.InsertAtTop(&content)?;
        self.target.SetRoot(&root)?;
        self.surface = Some(bitmap.cast()?);
        self.size = (w, h);
        Ok(())
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        let _ = self.target.Close();
        unsafe {
            let no = 0i32;
            let _ = DwmSetWindowAttribute(
                self.window,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                (&raw const no).cast(),
                4,
            );
        }
    }
}
