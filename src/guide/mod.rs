//! 指南书是非暂停的客户端屏幕，WP03 在客户端 tick 转交打开请求。
use mod_api::*;
use crate::gui::{guide, pos::Rect};
use std::sync::Mutex;

struct Guide;
pub fn register(r: &mut dyn Registrar) {
    let key = r.item_key("buildcraftlib:guide");
    r.item_part(key, Guide);
    guide::register(open);
}

#[mod_api::horizon_part]
impl ItemPart for Guide {
    fn use_item(&self, host: HostSide<'_>, _: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        if let HostSide::Client(_) = host { guide::show("buildcraft:contents"); }
        Some(InteractionResult::Success)
    }
}

static PAGE: Mutex<usize> = Mutex::new(0);
fn open(host: &mut dyn ClientHost, page: &str) -> bool {
    page == "buildcraft:contents" && host.mod_screen_open("buildcraft")
}

fn origin([w,h]: [f32;2]) -> [f32;2] { [(w/2.-193.).floor(),(h/2.-124.).floor()] }

pub fn click(host: &dyn ClientHost, screen: &ScreenView<'_>, button:i32) -> bool {
    if screen.id!="mod" || host.mod_screen()!=Some("buildcraft") || button!=0 {return false;}
    let [_,_,w,h]=screen.rect;
    let [x,y]=origin([w,h]);
    let mut page=PAGE.lock().unwrap();
    let area=if *page==0 {Rect::new(23.,25.,168.,20.)}else{Rect::new(344.,211.,24.,18.)};
    if area.offset(x,y).contains(screen.mouse){*page+=1;}
    true
}

pub fn draw(host:&dyn ClientHost,e:&mut ScreenRenderPostEvent<'_>){
    if e.screen.id!="mod" || host.mod_screen()!=Some("buildcraft"){return;}
    let d=&mut *e.draw;
    let [x,y]=origin(d.size());
    let page=*PAGE.lock().unwrap();
    for (i,name) in ["left_page_first","right_page"].iter().enumerate(){
        d.sprite(&format!("buildcraftlib:gui/guide/{name}"),[0.,0.,193.,248.],[x+193.*i as f32,y,193.,248.],None);
    }
    d.text(if page==0 {"Contents"} else {"Gate"},[x+23.,y+10.],0xff8f6d43,false);
    if page==0 { d.text("Gate",[x+23.,y+25.],0xff30251d,false);return; }
    for (i,s) in include_str!("gate.txt").lines().flat_map(|l| l.as_bytes().chunks(26)).skip((page-1)*36).take(36).enumerate(){
        d.text(&String::from_utf8_lossy(s),[x+23.+174.*(i/18) as f32,y+25.+10.*(i%18) as f32],0xff30251d,false);
    }
    d.sprite("buildcraftlib:gui/guide/icons",[0.,139.,18.,10.],[x+347.,y+215.,18.,10.],None);
}
