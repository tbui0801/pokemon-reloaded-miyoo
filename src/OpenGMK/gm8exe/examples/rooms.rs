// rooms <exe> <word>: size and views of the rooms whose name contains the word.
fn main(){
 let a=gm8exe::reader::from_exe(std::fs::read(std::env::args().nth(1).unwrap()).unwrap(),None::<fn(&str)>,false,true).map_err(|e|e.to_string()).unwrap();
 let w=std::env::args().nth(2).unwrap().to_lowercase();
 for (i,r) in a.rooms.iter().enumerate(){if let Some(r)=r{let n=String::from_utf8_lossy(&r.name.0).into_owned();if n.to_lowercase().contains(&w){println!("{i} {n} {}x{} speed {} views {} {:?}",r.width,r.height,r.speed,r.views_enabled,r.views.iter().filter(|v|v.visible).map(|v|(v.source_x,v.source_y,v.source_w,v.source_h,v.port_w,v.port_h)).collect::<Vec<_>>())}}}
}
