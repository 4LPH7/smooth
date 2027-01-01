#[allow(non_snake_case, unused, unexpected_cfgs)]
mod bindings {
    pub use windows::{Foundation, System, UI};
    pub mod graphics {
        pub use windows::Graphics::*;
        #[path="C:/Users/arula/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/windows-0.62.2/src/Windows/Graphics/Capture/mod.rs"] pub mod capture;
    }
    pub use windows::Win32::Graphics;
    pub mod system {pub mod rt {
        #[path="C:/Users/arula/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/windows-0.62.2/src/Windows/Win32/System/WinRT/Direct3D11/mod.rs"] pub mod d3d;
    }}
}
#[test]
fn native_preview() -> Result<()> {
    use windows::core::Interface;
    use bindings::{graphics::capture::*,system::rt::d3d::*};
    use windows::Graphics::DirectX::{DirectXPixelFormat,Direct3D11::IDirect3DDevice};
    use windows::Win32::{Foundation::HMODULE,Graphics::{Direct3D::*,Direct3D11::*,Dxgi::IDXGIDevice},UI::WindowsAndMessaging::*};
    use smooth_compose::{Backdrop,GlassStyle,parts::Lens};
    use crate::surface::{Surface,Cx};
    use std::io::Write;
    unsafe {
        let _q=CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA })?;
        let gfx=Gfx::new()?;
        let c=&gfx.compositor;
        let top=std::env::var("DEMO_TOP").is_ok();
        let st0=demo(true,None,Some(rgb(0x80c6ff)));
        let mut st=st0;
        st.tab=Tab::Todo;
        st.code=None;
        st.cfg.bar.order=vec![Island::Status,Island::Pill,Island::Memory];
        st.cfg.look.frosted_panels=true;
        st.cfg.bar.floating_panels=true;
        let (w,h)=(720.,936.);
        let mut ctx=Ctx{apps:0,monitor:1,w,h};
        let closed=layout::islands(&st,&gfx.shared,&mut ctx,None);
        let size=views::size(&st,&gfx.shared,ctx,&What::Home);
        let opened=closed.clone();
        eprintln!("{closed:?} {opened:?}");
        let root=c.CreateContainerVisual()?;
        root.SetSize(windows_numerics::Vector2{X:w,Y:h})?;
        let bg=gfx.layer()?;
        let mut pixels=Vec::new();
        for j in 0..h as i32 {for i in 0..w as i32 {
            let x=i as f32/w;
            let y=j as f32/h;
            let k=0.48+0.2*(x*5.+1.).cos()+0.25*x;
            let s=y-k;
            let col=rgb(0x161a48).mix(rgb(0x6779d9),(0.92-1.5*s.abs()).max(0.)).mix(rgb(0xe999a3),((-s*9.0).exp().min((s*3.0).exp()))*(0.34+x*0.65)).mix(rgb(0x163070),(1./(1.+(-s*50.).exp()))*0.73);
            let u=((x*1.5+y*0.65+0.3)*std::f32::consts::TAU).sin();
            let col=col.mix(rgb(0x66dded),0.60*((u+1.)*0.5).powi(7));
            let col=col.mix(rgb(0xffb781),0.84*((1.-u)*0.5).powi(32));
            let p=smooth_compose::glass::ui_color(col);
            pixels.extend([p.B,p.G,p.R,255]);
        }}
        let wall=Bitmap::new(w as u32,h as u32,pixels);
        bg.paint(w,h,1.,|p|p.image(&wall,p.area(),0.,1.))?;
        root.Children()?.InsertAtTop(&bg.visual)?;
        let mut style=GlassStyle::new(&gfx,Backdrop::Wallpaper(bg.brush().cast()?),1.,(1.,1.),(0.,1.))?;
        style.from_bottom=top;
        let motion=smooth_motion::Motion::default();
        let lens=Lens::new(&gfx)?;
        let cx=Cx{st:&st,gfx:&gfx,motion,lens:&lens,ctx,scale:1.};
        let mut bar=vec![];
        for (i,r) in &closed {
            if !opened.iter().any(|(j,_)|i==j){continue}
            let s=Surface::new(&cx,&style,(w,h),&What::Island(*i),*r,(0.5,if top{0.}else{1.}))?;
            s.glass.show()?;
            root.Children()?.InsertAtTop(&s.glass.root)?;
            bar.push((*i,s));
        }
        let (mut device,mut dc)=(None,None);
        D3D11CreateDevice(None,D3D_DRIVER_TYPE_HARDWARE,HMODULE::default(),D3D11_CREATE_DEVICE_BGRA_SUPPORT,None,D3D11_SDK_VERSION,Some(&mut device),None,Some(&mut dc))?;
        let (d,dc)=(device.unwrap(),dc.unwrap());
        let dev:IDirect3DDevice=CreateDirect3D11DeviceFromDXGIDevice(&d.cast::<IDXGIDevice>()?)?.cast()?;
        let item=GraphicsCaptureItem::CreateFromVisual(&root)?;
        let pool=Direct3D11CaptureFramePool::CreateFreeThreaded(&dev,DirectXPixelFormat::B8G8R8A8UIntNormalized,3,item.Size()?)?;
        let session=pool.CreateCaptureSession(&item)?;
        session.StartCapture()?;
        std::fs::create_dir_all("../../target").unwrap();
        let mut out=std::io::BufWriter::new(std::fs::File::create(if top {"../../target/up.bgra"} else {"../../target/down.bgra"}).unwrap());
        let mut times=std::fs::File::create(if top {"../../target/up.txt"} else {"../../target/down.txt"}).unwrap();
        let mut stage=None::<ID3D11Texture2D>;
        let t0=Instant::now();
        let mut state=0;
        let mut panel=None::<Surface>;
        while t0.elapsed().as_millis()<2700 {
            let mut msg=MSG::default();
            while PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){DispatchMessageW(&msg);}
            let ms=t0.elapsed().as_millis();
            let next=if ms<800{0}else if ms<2000{1}else{2};
            if next!=state {
                if next==1 {
                    let r=rect((w-size.0)/2.,h-size.1-76.,size.0,size.1);
                    let s=Surface::panel(&cx,&style,(w,h),&What::Home,r,(0.5,1.),true)?;
                    root.Children()?.InsertAtTop(&s.glass.root)?;
                    s.glass.reveal(true,1.,motion.reveal(true))?;
                    assert!(s.glass.tick(Instant::now())?.is_some());
                    panel=Some(s);
                } else if let Some(s)=&panel {
                    s.glass.reveal(false,1.,motion.reveal(false))?;
                }
            }
            if let Some(s)=&mut panel { s.tick(Instant::now()); }
            state=next;
            if let Ok(frame)=pool.TryGetNextFrame(){
                let src:ID3D11Texture2D=frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
                let mut desc=D3D11_TEXTURE2D_DESC::default();
                src.GetDesc(&mut desc);
                if stage.is_none(){
                    desc.Usage=D3D11_USAGE_STAGING;
                    desc.BindFlags=0;
                    desc.MiscFlags=0;
                    desc.CPUAccessFlags=D3D11_CPU_ACCESS_READ.0 as u32;
                    d.CreateTexture2D(&desc,None,Some(&mut stage))?;
                }
                let buf=stage.as_ref().unwrap();
                dc.CopyResource(buf,&src);
                let mut data=D3D11_MAPPED_SUBRESOURCE::default();
                dc.Map(buf,0,D3D11_MAP_READ,0,Some(&mut data))?;
                for j in 0..desc.Height{
                    out.write_all(std::slice::from_raw_parts(data.pData.cast::<u8>().add((j*data.RowPitch)as usize),desc.Width as usize*4)).unwrap();
                }
                dc.Unmap(buf,0);
                writeln!(times,"{} {}",ms,frame.SystemRelativeTime()?.Duration).unwrap();
                frame.Close()?;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        session.Close()?;
        pool.Close()?;
        use windows::Win32::System::Threading::*;
        let cpu=|| {
            let [mut a,mut b,mut k,mut u]=[windows::Win32::Foundation::FILETIME::default();4];
            GetProcessTimes(GetCurrentProcess(),&mut a,&mut b,&mut k,&mut u).unwrap();
            (k.dwLowDateTime as u64+u.dwLowDateTime as u64) as f64 / 10000.
        };
        for (_,s) in &mut bar {
            assert!(s.tick(Instant::now()).is_none());
        }
        let idle=Instant::now();
        let before=cpu();
        while idle.elapsed().as_secs()<5 {
            let _=MsgWaitForMultipleObjectsEx(None,5000-idle.elapsed().as_millis().min(5000) as u32,QS_ALLINPUT,MWMO_INPUTAVAILABLE);
            let mut msg=MSG::default();
            while PeekMessageW(&mut msg,None,0,0,PM_REMOVE).as_bool(){DispatchMessageW(&msg);}
        }
        eprintln!("idle cpu {}ms in {:?}",cpu()-before,idle.elapsed());
        assert!(stage.is_some());
    }
    Ok(())
}
