use crate::port::secondary::capture::{Capture, Frame};
use crate::configuration::config::Config;
use anyhow::Result;

#[cfg(windows)]
pub fn create_capture(config: &Config) -> Result<Box<dyn Capture>> {
    Ok(Box::new(capture_windows::DxgiCapture::new(config)?))
}

#[cfg(target_os = "linux")]
pub fn create_capture(config: &Config) -> Result<Box<dyn Capture>> {
    if config.force_x11 {
        return Ok(Box::new(capture_x11::X11Capture::new(config)?));
    }
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_default();
    if session_type == "wayland" {
        Ok(Box::new(capture_wayland::WaylandCapture::new(config)?))
    } else {
        Ok(Box::new(capture_x11::X11Capture::new(config)?))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn create_capture(_config: &Config) -> Result<Box<dyn Capture>> {
    anyhow::bail!("Unsupported platform")
}

// -------------------- Windows (DXGI) --------------------
#[cfg(windows)]
mod capture_windows {
    use super::*;
    use windows::{
        Win32::Foundation::*,
        Win32::Graphics::Direct3D11::*,
        Win32::Graphics::Dxgi::*,
        Win32::System::Com::*,
        Win32::UI::WindowsAndMessaging::*,
    };
    use std::ptr;

    pub struct DxgiCapture {
        duplication: IDXGIOutputDuplication,
        width: u32,
        height: u32,
    }

    impl DxgiCapture {
        pub fn new(config: &Config) -> Result<Self> {
            unsafe {
                CoInitializeEx(ptr::null_mut(), COINIT_MULTITHREADED)?;
                let mut device: ID3D11Device = None;
                let mut context: ID3D11DeviceContext = None;
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    None,
                    D3D11_CREATE_DEVICE_FLAG_D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    &[],
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    ptr::null_mut(),
                    Some(&mut context),
                )?;
                let dxgi_device: IDXGIDevice = device.cast()?;
                let adapter = dxgi_device.GetAdapter()?;
                let output = adapter.GetOutput(0)?;
                let desc = output.GetDesc()?;
                let width = desc.ModeDesc.Width;
                let height = desc.ModeDesc.Height;

                let duplication = output.DuplicateOutput(&dxgi_device)?;
                Ok(Self { duplication, width, height })
            }
        }
    }

    impl Capture for DxgiCapture {
        fn capture_frame(&mut self) -> Result<Frame> {
            unsafe {
                let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
                let mut resource: IDXGIResource = None;
                let hr = self.duplication.AcquireNextFrame(0, &mut info, &mut resource);
                if hr != 0 {
                    return Err(anyhow::anyhow!("AcquireNextFrame failed: {}", hr));
                }
                let texture: ID3D11Texture2D = resource.cast()?;
                let desc = texture.GetDesc()?;
                let width = desc.Width;
                let height = desc.Height;

                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                let mut context: ID3D11DeviceContext = self.duplication.GetDevice()?.cast()?;
                context.Map(&texture, 0, D3D11_MAP_READ, 0, &mut mapped)?;

                let pitch = mapped.RowPitch as usize;
                let row_bytes = (width as usize) * 4;
                let mut data = Vec::with_capacity((width * height * 4) as usize);
                for y in 0..height as usize {
                    let src = mapped.pData.offset((y * pitch) as isize) as *const u8;
                    let dst = &mut data[y * row_bytes..][..row_bytes];
                    dst.copy_from_slice(std::slice::from_raw_parts(src, row_bytes));
                }
                context.Unmap(&texture, 0);
                self.duplication.ReleaseFrame()?;
                Ok(Frame { data, width, height })
            }
        }

            }
}

// -------------------- Linux (X11) --------------------
#[cfg(target_os = "linux")]
mod capture_x11 {
    use super::*;
    use x11::xlib::*;
    use std::os::raw::{c_int, c_uint, c_void};
    use std::ptr;

    pub struct X11Capture {
        display: *mut Display,
        window: Window,
        width: u32,
        height: u32,
    }

    impl X11Capture {
        pub fn new(config: &Config) -> Result<Self> {
            unsafe {
                let display = XOpenDisplay(ptr::null());
                if display.is_null() {
                    anyhow::bail!("Cannot open X display");
                }
                let screen = XDefaultScreen(display);
                let root = XRootWindow(display, screen);

                let window = if let Some(name) = &config.capture_window {
                    find_window_by_name(display, root, name).unwrap_or(root)
                } else {
                    root
                };

                let mut attrs: XWindowAttributes = std::mem::zeroed();
                XGetWindowAttributes(display, window, &mut attrs);
                let width = attrs.width as u32;
                let height = attrs.height as u32;

                Ok(Self { display, window, width, height })
            }
        }
    }

    impl Drop for X11Capture {
        fn drop(&mut self) {
            unsafe { XCloseDisplay(self.display); }
        }
    }

    impl Capture for X11Capture {
        fn capture_frame(&mut self) -> Result<Frame> {
            unsafe {
                let image = XGetImage(
                    self.display,
                    self.window,
                    0, 0,
                    self.width as c_uint,
                    self.height as c_uint,
                    XAllPlanes(),
                    ZPixmap,
                );
                if image.is_null() {
                    anyhow::bail!("XGetImage failed");
                }
                let width = self.width;
                let height = self.height;
                let mut data = Vec::with_capacity((width * height * 4) as usize);
                for y in 0..height {
                    for x in 0..width {
                        let pixel = XGetPixel(image, x as c_int, y as c_int);
                        let r = (pixel >> 16) & 0xFF;
                        let g = (pixel >> 8) & 0xFF;
                        let b = pixel & 0xFF;
                        data.push(b as u8);
                        data.push(g as u8);
                        data.push(r as u8);
                        data.push(255);
                    }
                }
                XDestroyImage(image);
                Ok(Frame { data, width, height })
            }
        }
    }

    unsafe fn find_window_by_name(display: *mut Display, root: Window, name: &str) -> Option<Window> {
        let mut root_return = 0;
        let mut parent_return = 0;
        let mut children_return = ptr::null_mut();
        let mut nchildren_return = 0;
        if XQueryTree(display, root, &mut root_return, &mut parent_return, &mut children_return, &mut nchildren_return) == 0 {
            return None;
        }
        let children = std::slice::from_raw_parts(children_return, nchildren_return as usize);
        for &child in children {
            let mut name_ptr = ptr::null_mut();
            if XFetchName(display, child, &mut name_ptr) != 0 {
                if !name_ptr.is_null() {
                    let window_name = std::ffi::CStr::from_ptr(name_ptr).to_string_lossy();
                    XFree(name_ptr as *mut c_void);
                    if window_name.contains(name) {
                        XFree(children_return as *mut c_void);
                        return Some(child);
                    }
                }
            }
            if let Some(found) = find_window_by_name(display, child, name) {
                XFree(children_return as *mut c_void);
                return Some(found);
            }
        }
        XFree(children_return as *mut c_void);
        None
    }
}

// -------------------- Linux (Wayland) --------------------
#[cfg(target_os = "linux")]
mod capture_wayland {
    use super::*;
    use ashpd::desktop::screencast::{CursorMode, PersistMode, Screencast, SourceType};
    use ashpd::WindowIdentifier;
    use pipewire as pw;
    use pipewire::properties::properties;
    use std::os::fd::{FromRawFd, OwnedFd};
    use std::sync::{mpsc, Arc, Mutex};

    #[derive(Default)]
    struct CaptureState {
        format: Option<pw::spa::param::video::VideoFormat>,
        width: u32,
        height: u32,
        frame: Option<Frame>,
    }

    pub struct WaylandCapture {
        state: Arc<Mutex<CaptureState>>,
        width: u32,
        height: u32,
    }

    impl WaylandCapture {
        pub fn new(_config: &Config) -> Result<Self> {
            let state = Arc::new(Mutex::new(CaptureState::default()));
            let dims = Arc::new(Mutex::new((1920u32, 1080u32)));
            let (tx, rx) = mpsc::channel::<Result<(), String>>();

            let state_thread = state.clone();
            let dims_thread = dims.clone();
            std::thread::spawn(move || {
                run_capture_loop(state_thread, dims_thread, tx);
            });

            match rx.recv() {
                Ok(Ok(())) => {
                    let (width, height) = *dims.lock().unwrap();
                    Ok(Self { state, width, height })
                }
                Ok(Err(e)) => anyhow::bail!("Wayland capture setup failed: {}", e),
                Err(_) => anyhow::bail!("Wayland capture thread panicked during setup"),
            }
        }
    }

    fn run_capture_loop(
        state: Arc<Mutex<CaptureState>>,
        dims: Arc<Mutex<(u32, u32)>>,
        tx: mpsc::Sender<Result<(), String>>,
    ) {
        pw::init();

        let result = (|| -> anyhow::Result<()> {
            let mainloop = pw::main_loop::MainLoopRc::new(None)?;
            let context = pw::context::ContextRc::new(&mainloop, None)?;

            let rt = tokio::runtime::Runtime::new()?;
            let (fd, node_id, size) = rt.block_on(async {
                let screencast = Screencast::new().await?;
                let session = screencast.create_session().await?;
                let request = screencast
                    .select_sources(
                        &session,
                        CursorMode::Hidden,
                        SourceType::Monitor.into(),
                        false,
                        None,
                        PersistMode::DoNot,
                    )
                    .await?;
                request.response()?;

                let request = screencast
                    .start(&session, &WindowIdentifier::default())
                    .await?;
                let streams = request.response()?;
                let stream = streams
                    .streams()
                    .iter()
                    .next()
                    .ok_or(anyhow::anyhow!("No screencast stream selected"))?;
                let node_id = stream.pipe_wire_node_id();
                let size = stream.size();

                let fd = screencast.open_pipe_wire_remote(&session).await?;
                Ok::<_, anyhow::Error>((fd, node_id, size))
            })?;

            let (width, height) = size
                .map(|(w, h)| (w.max(1) as u32, h.max(1) as u32))
                .unwrap_or((1920, 1080));
            *dims.lock().unwrap() = (width, height);

            let core = context.connect_fd_rc(unsafe { OwnedFd::from_raw_fd(fd) }, None)?;
            let stream_box = pw::stream::StreamBox::new(
                &core,
                "runascii-screencast",
                properties! {
                    *pw::keys::MEDIA_TYPE => "Video",
                    *pw::keys::MEDIA_CATEGORY => "Capture",
                    *pw::keys::MEDIA_ROLE => "Screen",
                },
            )?;

            let state_param = state.clone();
            let state_process = state.clone();
            let listener = stream_box
                .add_local_listener_with_user_data(())
                .param_changed(move |_, _, id, param| {
                    if id != pw::spa::param::ParamType::Format.as_raw() {
                        return;
                    }
                    let Some(param) = param else { return };
                    let Ok((media_type, media_subtype)) =
                        pw::spa::param::format_utils::parse_format(param)
                    else {
                        return;
                    };
                    if media_type != pw::spa::param::format::MediaType::Video
                        || media_subtype != pw::spa::param::format::MediaSubtype::Raw
                    {
                        return;
                    }
                    let mut info = pw::spa::param::video::VideoInfoRaw::default();
                    if info.parse(param).is_err() {
                        return;
                    }
                    let mut guard = state_param.lock().unwrap();
                    guard.format = Some(info.format());
                    guard.width = info.size().width;
                    guard.height = info.size().height;
                })
                .process(move |stream, _| {
                    if let Some(mut buffer) = stream.dequeue_buffer() {
                        let datas = buffer.datas_mut();
                        if datas.is_empty() {
                            return;
                        }
                        let data = &mut datas[0];
                        let stride = data.chunk().stride().max(0) as usize;
                        let Some(bytes) = data.data() else { return };

                        let (format, w, h) = {
                            let guard = state_process.lock().unwrap();
                            (guard.format, guard.width, guard.height)
                        };
                        if w == 0 || h == 0 {
                            return;
                        }
                        let Some(frame) = convert_bgra(bytes, stride, w, h, format) else {
                            return;
                        };
                        let mut guard = state_process.lock().unwrap();
                        guard.frame = Some(Frame {
                            data: frame,
                            width: w,
                            height: h,
                        });
                    }
                })
                .register()?;

            let size = pw::spa::utils::Rectangle { width, height };
            let obj = pw::spa::pod::object!(
                pw::spa::utils::SpaTypes::ObjectParamFormat,
                pw::spa::param::ParamType::EnumFormat,
                pw::spa::pod::property!(
                    pw::spa::param::format::FormatProperties::MediaType,
                    Id,
                    pw::spa::param::format::MediaType::Video
                ),
                pw::spa::pod::property!(
                    pw::spa::param::format::FormatProperties::MediaSubtype,
                    Id,
                    pw::spa::param::format::MediaSubtype::Raw
                ),
                pw::spa::pod::property!(
                    pw::spa::param::format::FormatProperties::VideoFormat,
                    Choice,
                    Enum,
                    Id,
                    pw::spa::param::video::VideoFormat::BGRx,
                    pw::spa::param::video::VideoFormat::RGBx,
                    pw::spa::param::video::VideoFormat::RGBA,
                    pw::spa::param::video::VideoFormat::RGB
                ),
                pw::spa::pod::property!(
                    pw::spa::param::format::FormatProperties::VideoSize,
                    Choice,
                    Range,
                    Rectangle,
                    size,
                    pw::spa::utils::Rectangle { width: 1, height: 1 },
                    pw::spa::utils::Rectangle { width: 16384, height: 16384 }
                ),
                pw::spa::pod::property!(
                    pw::spa::param::format::FormatProperties::VideoFramerate,
                    Choice,
                    Range,
                    Fraction,
                    pw::spa::utils::Fraction { num: 30, denom: 1 },
                    pw::spa::utils::Fraction { num: 0, denom: 1 },
                    pw::spa::utils::Fraction { num: 120, denom: 1 }
                ),
            );
            let values: Vec<u8> =
                pw::spa::pod::serialize::PodSerializer::serialize(
                    std::io::Cursor::new(Vec::new()),
                    &pw::spa::pod::Value::Object(obj),
                )
                .expect("failed to serialize stream format")
                .0
                .into_inner();
            let pod = pw::spa::pod::Pod::from_bytes(&values)
                .expect("failed to parse serialized stream format");
            let mut params = [pod];

            stream_box.connect(
                pw::spa::utils::Direction::Input,
                Some(node_id),
                pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
                &mut params,
            )?;

            let _listener = listener;
            let _ = tx.send(Ok(()));
            mainloop.run();
            Ok(())
        })();

        if let Err(e) = result {
            let _ = tx.send(Err(format!("{:#}", e)));
        }
    }

    impl Capture for WaylandCapture {
        fn capture_frame(&mut self) -> Result<Frame> {
            let guard = self.state.lock().unwrap();
            if let Some(frame) = guard.frame.clone() {
                Ok(frame)
            } else {
                let size = (self.width * self.height * 4) as usize;
                let data = vec![0u8; size];
                Ok(Frame { data, width: self.width, height: self.height })
            }
        }

            }

    fn convert_bgra(
        bytes: &[u8],
        stride: usize,
        width: u32,
        height: u32,
        format: Option<pw::spa::param::video::VideoFormat>,
    ) -> Option<Vec<u8>> {
        use pw::spa::param::video::VideoFormat;

        let Some(format) = format else { return None };
        let bpp = if format == VideoFormat::RGB { 3 } else { 4 };
        let row_bytes = (width as usize) * bpp;
        let stride = if stride >= row_bytes { stride } else { row_bytes };
        let swapped = format != VideoFormat::BGRx
            && format != VideoFormat::BGRA
            && format != VideoFormat::BGR;

        let mut out = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height as usize {
            let row_start = y * stride;
            let row = bytes.get(row_start..row_start + row_bytes)?;
            for px in row.chunks_exact(bpp) {
                let (r, g, b) = if swapped { (px[0], px[1], px[2]) } else { (px[2], px[1], px[0]) };
                out.push(b);
                out.push(g);
                out.push(r);
                out.push(255);
            }
        }
        Some(out)
    }
}

