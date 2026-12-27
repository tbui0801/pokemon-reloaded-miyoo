// Script size distribution and which drawing/file functions the game's code uses.
use std::collections::BTreeMap;
fn main(){
 let a=gm8exe::reader::from_exe(std::fs::read(std::env::args().nth(1).unwrap()).unwrap(),None::<fn(&str)>,false,true).map_err(|e|e.to_string()).unwrap();
 let mut v:Vec<_>=a.scripts.iter().flatten().map(|s|(s.source.0.len(),String::from_utf8_lossy(&s.name.0).into_owned())).collect();
 v.sort();v.reverse();
 println!("top {:?}",&v[..25]);
 for t in [1024,4096,16384,65536,262144]{let x:Vec<_>=v.iter().filter(|s|s.0>=t).collect();println!(">= {t}: {} scripts, {} KB",x.len(),x.iter().map(|s|s.0).sum::<usize>()/1024)}
 let mut c:BTreeMap<String,usize>=BTreeMap::new();
 let mut add=|b:&[u8]|{for w in b.split(|c|!(c.is_ascii_alphanumeric()||*c==b'_')){if ["d3d_","draw_","surface_","screen_","sprite_","background_","sound_","file_","FMOD","external_","texture_","vertex_","part_","window_","display_"].iter().any(|p|w.starts_with(p.as_bytes())){*c.entry(String::from_utf8_lossy(w).into_owned()).or_default()+=1}}};
 for s in a.scripts.iter().flatten(){add(&s.source.0)}
 let mut ev=0;
 for o in a.objects.iter().flatten(){for e in &o.events{for (_,acts) in e{for x in acts{add(&x.fn_code.0);ev+=x.fn_code.0.len();for p in x.param_strings.iter(){add(&p.0);ev+=p.0.len()}}}}}
 println!("object event code {} KB",ev/1024);
 let mut c:Vec<_>=c.into_iter().filter(|x|x.1>1).collect();c.sort_by_key(|x|std::cmp::Reverse(x.1));
 println!("{}",c.iter().take(130).map(|(k,n)|format!("{k}:{n}")).collect::<Vec<_>>().join(" "));
}
